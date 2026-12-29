//! Demo scenarios: a folder of clips set up in a known state, so the app can take the README
//! screenshots itself (`frename --demo <scenario.toml> --out <png>`).
//!
//! A scenario names clips from a source folder and the name, comment, subtitles and clip
//! markers each copy gets. [`stage`] builds that folder somewhere disposable; [`seed`] points the
//! app's stored state (window, panels, settings, last session) at it, so the app opens it the
//! normal way.

use std::path::{Component, Path, PathBuf};
use std::time::{Duration, SystemTime};

use serde::Deserialize;

use crate::db::{AppSettings, AppStateStore, WindowGeometry};
use crate::{CommentStorage, FolderAndFile};

/// One demo screenshot: the folder to stage and the app state to show.
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DemoScenario {
    /// Folder the clips are copied from, relative to the scenario file.
    pub source: PathBuf,
    /// Name of the staged file to open (one of `files[].name`).
    pub open: String,
    /// Where to pause the video, in seconds.
    #[serde(default)]
    pub seek: f32,
    /// Where playback stopped in the open clip last time, in seconds (#161): it opens a little
    /// before, with the note that says so, instead of seeking to `seek`.
    #[serde(default)]
    pub resume: Option<f32>,
    /// The subtitle file the open clip shows, picked as an editor would (#242): the extension
    /// of the file (`capt`, `ass`, `ssa`, `premiere.json`, `srt`).
    #[serde(default)]
    pub subtitle_choice: Option<String>,
    /// Window size in logical pixels: width, height.
    pub window: [u32; 2],
    /// Widths of the video panel and the file list panel.
    pub panels: [f32; 2],
    /// Open the subtitle list over the picture (the CC button).
    #[serde(default)]
    pub subtitle_list: bool,
    /// Open the marker list over the picture (the ◆ button).
    #[serde(default)]
    pub marker_list: bool,
    /// Open the search bar over the side list with this text typed (#170).
    #[serde(default)]
    pub side_search: Option<String>,
    /// Type this text into the tag search (#418: a name a file name cannot hold).
    #[serde(default)]
    pub tag_filter: Option<String>,
    /// Then check or uncheck the tag the keys are on, as `Enter` in the tag search does (#526:
    /// a tag that would make a sidecar's name too long).
    #[serde(default)]
    pub toggle_tag: bool,
    /// Open **More** (the `⋯` button of the video controls), to show what a narrow pane folds
    /// into it.
    #[serde(default)]
    pub more: bool,
    /// Show the time readout as it looks while a frame step is slow (#196).
    #[serde(default)]
    pub slow_step: bool,
    /// Open the time field of the player with this text typed in (#308).
    #[serde(default)]
    pub time_edit: Option<String>,
    /// How times are written (#309): `default`, `premiere` or `resolve`.
    #[serde(default)]
    pub timecode_style: Option<String>,
    /// Show the time field as an `Enter` the text did not pass leaves it (red edge).
    #[serde(default)]
    pub time_edit_invalid: bool,
    /// Show the open clip's marker with this name as being described with AI (its row's turning
    /// loader and stop button), without sending a request.
    #[serde(default)]
    pub describing: Option<String>,
    /// Show every unnamed marker of the open clip as "Describe N unnamed" would leave them (the
    /// first few being described, the others waiting), without sending a request.
    #[serde(default)]
    pub describing_unnamed: bool,
    /// Show the note a marker's "Describe with AI" leaves when the AI declined the clip (#683),
    /// without sending a request.
    #[serde(default)]
    pub marker_declined: bool,
    /// Show "Describe N unnamed" asking whether to send, with the price (for more unnamed markers
    /// than it sends without asking), without sending a request.
    #[serde(default)]
    pub confirming_describe_unnamed: bool,
    /// In batch mode, show the running "Describe with AI" job on its first file as a request
    /// that waits this many seconds (rate limit) before it is sent again, without sending one.
    #[serde(default)]
    pub ai_retry_wait_s: Option<u64>,
    /// In batch mode, show the running "Generate subtitles" job on its first file in this stage
    /// ("extracting", "uploading" or "transcribing"), without sending anything to Soniox.
    #[serde(default)]
    pub subtitles_stage: Option<String>,
    /// With `ai_retry_wait_s`: close the batch panel, so the job runs behind it and the
    /// strip over the file list's toolbar shows it (#249).
    #[serde(default)]
    pub close_batch_panel: bool,
    /// With `close_batch_panel`: press something the running job holds back (opening a folder),
    /// so the shot shows the note that says why.
    #[serde(default)]
    pub press_held: bool,
    /// With `ai_retry_wait_s`: two more one-clip runs wait in line behind the job, so the strip
    /// and the job page list them (#249).
    #[serde(default)]
    pub queue_waiting: bool,
    /// Turn the open clip by this many quarter turns clockwise (negative: counter-clockwise),
    /// as `Ctrl+Alt+→` / `←` do, after the seek. The shot is then taken while the note is still
    /// shown over the picture.
    #[serde(default)]
    pub rotate: i32,
    /// In batch mode (`--batch`), the action to select, by its English name ("Rotate videos").
    #[serde(default)]
    pub batch_action: Option<String>,
    /// With `batch_action`: run it on the checked files, so the shot shows the job's report
    /// (it is taken after the job is done: the demo settles for seconds, a quick action takes
    /// less).
    #[serde(default)]
    pub batch_run: bool,
    /// With `batch_action` "Describe with AI": the job on the checked files ends at once with
    /// each clip done but its description file kept as it was, so the report shows its table
    /// (#388); nothing is sent.
    #[serde(default)]
    pub describe_files_kept: bool,
    /// With `batch_action` "Describe with AI": the job on the checked files ends at once with
    /// each clip failed for one of the reasons of #683 (blank, sexual content, refused,
    /// blocked by the provider), in that order; nothing is sent.
    #[serde(default)]
    pub describe_declined: bool,
    /// Files to Ctrl+click in order, by name, after the seek: builds a multi-selection the way
    /// a click does (issue #60), turning batch mode on. Independent of `--batch`.
    #[serde(default)]
    pub ctrl_click: Vec<String>,
    /// One more file to Shift+click after `ctrl_click`, extending the selection to the range
    /// between it and the last Ctrl-clicked file (or `open`, if `ctrl_click` is empty).
    #[serde(default)]
    pub shift_click: Option<String>,
    /// A word to type in the file search bar (issue #99).
    #[serde(default)]
    pub search: Option<String>,
    /// Text to type into the open clip's comment (at its start), an edit that is not saved yet: after a
    /// second it is in the recovery journal, so the file name card says so (#155). Demo only.
    #[serde(default)]
    pub type_in_comment: Option<String>,
    /// Text to type into the notes for the AI (at their start), an edit that is not in the folder's
    /// tag file yet (#817). Demo only.
    #[serde(default)]
    pub type_in_ai_notes: Option<String>,
    /// Go on to the next file after the steps above, which saves the open one (#416: a comment
    /// that could not be saved says so).
    #[serde(default)]
    pub next_file: bool,
    /// The name of the staged folder (it shows in the recent folders); `folder` when not given.
    #[serde(default)]
    pub folder_name: Option<String>,
    /// Folders opened before this one, newest first (#63): they fill the recent folders list.
    #[serde(default)]
    pub recent: Vec<DemoRecent>,
    /// Open the recent folders dropdown (the ▾ next to the open button).
    #[serde(default)]
    pub recent_menu: bool,
    /// Show the open video in fullscreen (demo only: the screenshot of the video controls over the
    /// picture, #307).
    #[serde(default)]
    pub fullscreen: bool,
    /// Let the comment box take the whole right panel (its expand button), so a long comment
    /// shows in full (README image, #164).
    #[serde(default)]
    pub comment_expanded: bool,
    /// The folder's notes for the AI (#310), written to its `.frename` when staged.
    #[serde(default)]
    pub ai_notes: Option<String>,
    /// The folder's `.frename` cannot be read or written, as on a write-protected card (#633):
    /// staged as a folder of that name.
    #[serde(default)]
    pub tag_file_blocked: bool,
    /// Comments are stored in the video (XMP) instead of `.comment.txt`, so the first words of a
    /// comment check the commented tag (#633).
    #[serde(default)]
    pub comments_in_video: bool,
    /// The staged files, oldest first: the file list shows them in this order.
    pub files: Vec<DemoFile>,
}

/// A folder opened before the staged one, for the recent folders list.
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DemoRecent {
    /// Where it is, under the work folder's `recent` folder (`Shoots/2026-09 Lisbon`).
    pub folder: String,
    /// The folder does not exist (a disconnected drive): it is listed, shown as not found.
    #[serde(default)]
    pub missing: bool,
    /// How long ago it was opened.
    #[serde(default)]
    pub minutes_ago: u64,
}

/// One staged file.
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DemoFile {
    /// Clip in `source` to copy.
    pub from: String,
    /// Name of the copy, tags included.
    pub name: String,
    /// Comment, saved as `.comment.txt`.
    #[serde(default)]
    pub comment: Option<String>,
    /// Subtitles, saved as the `.srt` next to the copy.
    #[serde(default)]
    pub subtitles: Option<String>,
    /// Subtitles, saved as the `.ass` next to the copy (#218).
    #[serde(default)]
    pub subtitles_ass: Option<String>,
    /// A Premiere Pro transcript (its JSON), saved as the `.premiere.json` next to the copy (#219).
    #[serde(default)]
    pub transcript: Option<String>,
    /// A CAPT file (its text), saved as the `.capt` next to the copy (#387).
    #[serde(default)]
    pub capt: Option<String>,
    /// Clip markers written into the copy's XMP, one line each as a comment holds them:
    /// `0:06.120 — City lights`, `0:41-0:47 — Lion — roars twice`.
    #[serde(default)]
    pub markers: Vec<String>,
}

/// Why a scenario cannot be used.
#[derive(Debug, PartialEq, Eq)]
pub struct DemoError(pub String);

impl std::fmt::Display for DemoError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for DemoError {}

impl DemoScenario {
    /// Parse and check a scenario file's text.
    pub fn parse(text: &str) -> Result<Self, DemoError> {
        let scenario: Self = toml::from_str(text).map_err(|e| DemoError(e.to_string()))?;
        scenario.check()?;
        Ok(scenario)
    }

    fn check(&self) -> Result<(), DemoError> {
        let names = self.files.iter().map(|f| f.name.as_str());
        let plain = |name: &str| {
            let mut parts = Path::new(name).components();
            matches!(
                (parts.next(), parts.next()),
                (Some(Component::Normal(_)), None)
            ) && !name.contains(['/', '\\'])
        };
        for file in &self.files {
            for name in [&file.from, &file.name] {
                if !plain(name) {
                    return Err(DemoError(format!("not a plain file name: {name:?}")));
                }
            }
            if let Some(bad) = file
                .markers
                .iter()
                .find(|line| crate::parse_marker_line(line).is_none())
            {
                return Err(DemoError(format!(
                    "{:?}: marker {bad:?} is not `<time> — <name>`",
                    file.name
                )));
            }
        }
        if let Some(choice) = &self.subtitle_choice {
            if crate::SubtitleFormat::from_name(choice).is_none() {
                return Err(DemoError(format!(
                    "subtitle_choice = {choice:?} is not capt, ass, ssa, premiere.json or srt"
                )));
            }
        }
        if !names.clone().any(|n| n == self.open) {
            return Err(DemoError(format!(
                "open = {:?} is not one of the staged files",
                self.open
            )));
        }
        // The demo waits for the video to be ready before it takes the screenshot.
        let extension = Path::new(&self.open)
            .extension()
            .and_then(|e| e.to_str())
            .unwrap_or_default();
        if crate::FileKind::from_extension(extension) != crate::FileKind::Video {
            return Err(DemoError(format!("open = {:?} is not a video", self.open)));
        }
        let mut sorted: Vec<&str> = names.collect();
        sorted.sort_unstable();
        if let Some(pair) = sorted.windows(2).find(|w| w[0] == w[1]) {
            return Err(DemoError(format!("{:?} is staged twice", pair[0])));
        }
        if self.window.contains(&0) {
            return Err(DemoError("window size must not be zero".into()));
        }
        for recent in &self.recent {
            let relative = Path::new(&recent.folder);
            if recent.folder.is_empty()
                || !relative
                    .components()
                    .all(|part| matches!(part, Component::Normal(_)))
            {
                return Err(DemoError(format!(
                    "recent folder {:?} is not a plain relative path",
                    recent.folder
                )));
            }
        }
        if let Some(name) = &self.folder_name {
            if name.is_empty() || name.contains(['/', '\\']) {
                return Err(DemoError(format!("not a plain folder name: {name:?}")));
            }
        }
        let staged = |name: &str| self.files.iter().any(|f| f.name == name);
        for name in &self.ctrl_click {
            if !staged(name) {
                return Err(DemoError(format!(
                    "ctrl_click = {name:?} is not one of the staged files"
                )));
            }
        }
        if let Some(name) = &self.shift_click {
            if !staged(name) {
                return Err(DemoError(format!(
                    "shift_click = {name:?} is not one of the staged files"
                )));
            }
        }
        Ok(())
    }
}

/// Copy the scenario's files from `scenario_dir`/`source` into `into` (created if missing) and
/// write their comments, subtitles and clip markers. Returns the path of the file to open.
/// The source folder is only read.
pub fn stage(
    scenario: &DemoScenario,
    scenario_dir: &Path,
    into: &Path,
) -> std::io::Result<PathBuf> {
    let source = scenario_dir.join(&scenario.source);
    std::fs::create_dir_all(into)?;
    // The list is ordered by modification time: space the copies a minute apart, in order.
    let start = SystemTime::now() - Duration::from_secs(60 * (scenario.files.len() as u64 + 1));
    for (index, file) in scenario.files.iter().enumerate() {
        let target = into.join(&file.name);
        std::fs::copy(source.join(&file.from), &target)?;
        std::fs::File::options()
            .write(true)
            .open(&target)?
            .set_modified(start + Duration::from_secs(60 * index as u64))?;
        if let Some(comment) = &file.comment {
            // Written here, not with `save_comment`, which only logs a failed write.
            std::fs::write(
                crate::comment::comment_path(&target),
                format!("\u{feff}{}", comment.trim()),
            )?;
        }
        if let Some(subtitles) = &file.subtitles {
            std::fs::write(crate::subtitle_path(&target), subtitles)?;
        }
        if let Some(subtitles) = &file.subtitles_ass {
            std::fs::write(target.with_extension("ass"), subtitles)?;
        }
        if let Some(transcript) = &file.transcript {
            std::fs::write(target.with_extension("premiere.json"), transcript)?;
        }
        if let Some(capt) = &file.capt {
            std::fs::write(crate::capt_path(&target), capt)?;
        }
        if !file.markers.is_empty() {
            // Each line was checked by `DemoScenario::check`.
            let markers: Vec<crate::Marker> = file
                .markers
                .iter()
                .filter_map(|line| crate::parse_marker_line(line))
                .map(|line| {
                    let mut marker = crate::Marker::new(line.start_ms);
                    marker.duration_ms = line.duration_ms;
                    marker.name = line.name;
                    marker.comment = line.comment;
                    marker.color = line.color;
                    marker
                })
                .collect();
            crate::metadata::save_markers(&target, &markers, &Default::default())
                .map_err(|e| std::io::Error::other(format!("{}: {e}", file.name)))?;
        }
    }
    if let Some(notes) = &scenario.ai_notes {
        if !crate::FolderTagStore::set_ai_notes(into, notes) {
            return Err(std::io::Error::other("the AI notes were not saved"));
        }
    }
    if scenario.tag_file_blocked {
        let tag_file = into.join(".frename");
        if tag_file.is_file() {
            std::fs::remove_file(&tag_file)?;
        }
        std::fs::create_dir_all(&tag_file)?;
    }
    // The folders opened before: empty ones, except those that are meant to be gone.
    for recent in scenario.recent.iter().filter(|r| !r.missing) {
        std::fs::create_dir_all(recent_root(into).join(&recent.folder))?;
    }
    Ok(into.join(&scenario.open))
}

/// Where a scenario's recent folders are: next to the staged folder, in `recent`.
fn recent_root(staged: &Path) -> PathBuf {
    staged.parent().unwrap_or(staged).join("recent")
}

/// Store the app state the scenario shows: window at the top left with its size and panel
/// widths, videos paused when opened, comments in `.comment.txt` (a staged comment is one; in
/// the video with `comments_in_video`), and
/// `file` in `folder` as the last session, so the app opens it on start. `monochrome_tags` turns
/// on that setting; `ui_language` is the UI language setting (empty: the OS language).
pub fn seed(
    store: &dyn AppStateStore,
    scenario: &DemoScenario,
    folder: &Path,
    file: &Path,
    monochrome_tags: bool,
    ui_language: &str,
) {
    let [width, height] = scenario.window;
    store.set_window_state(WindowGeometry {
        x: 0.0,
        y: 0.0,
        width: width as f32,
        height: height as f32,
        is_maximized: false,
        monitor_width: 0.0,
        monitor_height: 0.0,
        left_panel_width: scenario.panels[0],
        folder_panel_width: scenario.panels[1],
    });
    store.set_app_settings(AppSettings {
        autoplay_video: false,
        monochrome_tags,
        comment_storage: if scenario.comments_in_video {
            CommentStorage::InVideo
        } else {
            CommentStorage::TextFile
        },
        ui_language: ui_language.to_string(),
        ..AppSettings::default()
    });
    // Oldest first, so the newest ends on top; the staged folder is the newest of all.
    let now = crate::recent_folders::now_ms();
    for recent in scenario.recent.iter().rev() {
        let opened = now - i64::try_from(recent.minutes_ago * 60_000).unwrap_or(0);
        store.record_recent_folder(
            &FolderAndFile::new(
                recent_root(folder).join(&recent.folder),
                None::<std::path::PathBuf>,
            ),
            opened,
        );
    }
    store.set_last_folder_and_file(&FolderAndFile::new(folder, Some(file)));
    if let Some(resume) = scenario.resume {
        store.set_playback_position(file, std::time::Duration::from_secs_f32(resume.max(0.0)));
    }
    if let Some(format) = scenario
        .subtitle_choice
        .as_deref()
        .and_then(crate::SubtitleFormat::from_name)
    {
        store.set_subtitle_choice(file, format);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Mutex;

    const MINIMAL: &str = r#"
source = "clips"
open = "pick.a.mp4"
window = [1920, 1009]
panels = [800, 400]
[[files]]
from = "a.mp4"
name = "pick.a.mp4"
"#;

    #[test]
    fn a_minimal_scenario_gets_defaults() {
        let scenario = DemoScenario::parse(MINIMAL).unwrap();
        assert_eq!(scenario.seek, 0.0);
        assert_eq!(scenario.resume, None);
        assert!(!scenario.more);
        assert_eq!(scenario.files[0].comment, None);
        assert!(scenario.files[0].markers.is_empty());
    }

    #[test]
    fn a_scenario_can_show_a_slow_step() {
        assert!(!DemoScenario::parse(MINIMAL).unwrap().slow_step);
        let text = MINIMAL.replace("[[files]]", "slow_step = true\n[[files]]");
        assert!(DemoScenario::parse(&text).unwrap().slow_step);
    }

    #[test]
    fn a_scenario_can_type_a_time() {
        assert_eq!(DemoScenario::parse(MINIMAL).unwrap().time_edit, None);
        let text = MINIMAL.replace(
            "[[files]]",
            "time_edit = \"1:xx\"\ntime_edit_invalid = true\n[[files]]",
        );
        let scenario = DemoScenario::parse(&text).unwrap();
        assert_eq!(scenario.time_edit.as_deref(), Some("1:xx"));
        assert!(scenario.time_edit_invalid);
    }

    #[test]
    fn a_scenario_can_open_more() {
        let text = MINIMAL.replace(
            "[[files]]",
            "more = true
[[files]]",
        );
        assert!(DemoScenario::parse(&text).unwrap().more);
    }

    #[test]
    fn a_scenario_can_show_a_marker_being_described() {
        let text = MINIMAL.replace("[[files]]", "describing = \"Lion\"\n[[files]]");
        let scenario = DemoScenario::parse(&text).unwrap();
        assert_eq!(scenario.describing.as_deref(), Some("Lion"));
        assert_eq!(DemoScenario::parse(MINIMAL).unwrap().describing, None);
    }

    #[test]
    fn a_scenario_can_queue_runs_behind_the_job() {
        let text = MINIMAL.replace("[[files]]", "queue_waiting = true\n[[files]]");
        assert!(DemoScenario::parse(&text).unwrap().queue_waiting);
        assert!(!DemoScenario::parse(MINIMAL).unwrap().queue_waiting);
    }

    #[test]
    fn a_scenario_can_press_something_a_running_job_holds() {
        let text = MINIMAL.replace("[[files]]", "press_held = true\n[[files]]");
        assert!(DemoScenario::parse(&text).unwrap().press_held);
        assert!(!DemoScenario::parse(MINIMAL).unwrap().press_held);
    }

    #[test]
    fn a_scenario_can_close_the_panel_of_a_running_job() {
        let text = MINIMAL.replace("[[files]]", "close_batch_panel = true\n[[files]]");
        assert!(DemoScenario::parse(&text).unwrap().close_batch_panel);
        assert!(!DemoScenario::parse(MINIMAL).unwrap().close_batch_panel);
    }

    #[test]
    fn a_scenario_can_show_a_subtitle_stage() {
        let text = MINIMAL.replace("[[files]]", "subtitles_stage = \"uploading\"\n[[files]]");
        assert_eq!(
            DemoScenario::parse(&text)
                .unwrap()
                .subtitles_stage
                .as_deref(),
            Some("uploading")
        );
        assert_eq!(DemoScenario::parse(MINIMAL).unwrap().subtitles_stage, None);
    }

    #[test]
    fn a_scenario_can_show_a_batch_request_waiting_to_retry() {
        let text = MINIMAL.replace("[[files]]", "ai_retry_wait_s = 8\n[[files]]");
        assert_eq!(DemoScenario::parse(&text).unwrap().ai_retry_wait_s, Some(8));
        assert_eq!(DemoScenario::parse(MINIMAL).unwrap().ai_retry_wait_s, None);
    }

    #[test]
    fn a_scenario_can_show_the_describe_all_question() {
        let text = MINIMAL.replace("[[files]]", "confirming_describe_unnamed = true\n[[files]]");
        assert!(
            DemoScenario::parse(&text)
                .unwrap()
                .confirming_describe_unnamed
        );
        assert!(
            !DemoScenario::parse(MINIMAL)
                .unwrap()
                .confirming_describe_unnamed
        );
    }

    #[test]
    fn a_scenario_can_show_the_unnamed_markers_being_described() {
        let text = MINIMAL.replace("[[files]]", "describing_unnamed = true\n[[files]]");
        assert!(DemoScenario::parse(&text).unwrap().describing_unnamed);
        assert!(!DemoScenario::parse(MINIMAL).unwrap().describing_unnamed);
    }

    #[test]
    fn a_scenario_can_show_a_declined_clip() {
        let batch = MINIMAL.replace("[[files]]", "describe_declined = true\n[[files]]");
        assert!(DemoScenario::parse(&batch).unwrap().describe_declined);
        let marker = MINIMAL.replace("[[files]]", "marker_declined = true\n[[files]]");
        assert!(DemoScenario::parse(&marker).unwrap().marker_declined);
        let plain = DemoScenario::parse(MINIMAL).unwrap();
        assert!(!plain.describe_declined && !plain.marker_declined);
    }

    #[test]
    fn a_scenario_can_block_the_tag_file() {
        let text = MINIMAL.replace("[[files]]", "tag_file_blocked = true\n[[files]]");
        let scenario = DemoScenario::parse(&text).unwrap();
        assert!(scenario.tag_file_blocked);
        assert!(!DemoScenario::parse(MINIMAL).unwrap().tag_file_blocked);
        let text = MINIMAL.replace("[[files]]", "comments_in_video = true\n[[files]]");
        assert!(DemoScenario::parse(&text).unwrap().comments_in_video);

        let root =
            std::env::temp_dir().join(format!("frename-demo-blocked-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let clips = root.join("clips");
        std::fs::create_dir_all(&clips).unwrap();
        for file in &scenario.files {
            std::fs::write(clips.join(&file.from), b"video").unwrap();
        }
        let staged = root.join("staged");
        stage(&scenario, &root, &staged).unwrap();
        assert!(staged.join(".frename").is_dir());
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn a_scenario_can_expand_the_comment() {
        let text = MINIMAL.replace("[[files]]", "comment_expanded = true\n[[files]]");
        assert!(DemoScenario::parse(&text).unwrap().comment_expanded);
        assert!(!DemoScenario::parse(MINIMAL).unwrap().comment_expanded);
    }

    #[test]
    fn unknown_keys_are_refused() {
        let text = MINIMAL.replace("[[files]]", "zoom = 2\n[[files]]");
        assert!(DemoScenario::parse(&text).is_err());
    }

    #[test]
    fn open_must_be_a_staged_file() {
        let text = MINIMAL.replace("open = \"pick.a.mp4\"", "open = \"b.mp4\"");
        assert!(DemoScenario::parse(&text).unwrap_err().0.contains("b.mp4"));
    }

    #[test]
    fn names_must_stay_inside_the_folder() {
        for bad in ["../x.mp4", "sub/x.mp4", "sub\\\\x.mp4", ".."] {
            let text = MINIMAL.replace("from = \"a.mp4\"", &format!("from = \"{bad}\""));
            assert!(DemoScenario::parse(&text).is_err(), "{bad}");
        }
    }

    #[test]
    fn markers_must_be_marker_lines() {
        let with_markers = |markers: &str| format!("{MINIMAL}markers = [{markers}]\n");
        assert!(DemoScenario::parse(&with_markers("\"0:06.120 — City\"")).is_ok());
        for bad in ["\"0:06\"", "\"City\"", "\"6 — x\""] {
            assert!(DemoScenario::parse(&with_markers(bad)).is_err(), "{bad}");
        }
    }

    #[test]
    fn only_a_video_can_be_opened() {
        let text = MINIMAL.replace("pick.a.mp4", "pick.a.jpg");
        assert!(DemoScenario::parse(&text)
            .unwrap_err()
            .0
            .contains("not a video"));
    }

    #[test]
    fn a_file_is_staged_once() {
        let text = format!("{MINIMAL}[[files]]\nfrom = \"a.mp4\"\nname = \"pick.a.mp4\"\n");
        assert!(DemoScenario::parse(&text).is_err());
    }

    fn temp_dir(name: &str) -> PathBuf {
        crate::test_support::fresh_dir(&format!("demo-test-{name}"))
    }

    #[test]
    fn staging_copies_renames_and_writes_sidecars_without_touching_the_source() {
        let root = temp_dir("stage");
        let clips = root.join("clips");
        std::fs::create_dir_all(&clips).unwrap();
        std::fs::write(clips.join("a.mp4"), b"video a").unwrap();
        let tiny = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/tiny.mov");
        std::fs::copy(&tiny, clips.join("b.mov")).unwrap();
        let text = r#"
source = "clips"
open = "wide.b.mov"
window = [1920, 1009]
panels = [800, 400]
[[files]]
from = "a.mp4"
name = "pick.a.mp4"
[[files]]
from = "b.mov"
name = "wide.b.mov"
comment = "nice"
subtitles = "1\n00:00:00,000 --> 00:00:02,000\nHello\n"
markers = ["0:00.100 [Red] — Start — first frames", "0:01 — Plain"]
"#;
        let scenario = DemoScenario::parse(text).unwrap();
        let into = root.join("staged");

        let open = stage(&scenario, &root, &into).unwrap();

        assert_eq!(open, into.join("wide.b.mov"));
        assert_eq!(crate::comment::load_comment(&open), "nice");
        assert!(std::fs::read_to_string(into.join("wide.b.srt"))
            .unwrap()
            .contains("Hello"));
        let markers = crate::metadata::load_markers(&open).unwrap();
        assert_eq!(markers.len(), 2);
        assert_eq!(
            (markers[0].start_ms, markers[0].name.as_str()),
            (100, "Start")
        );
        // A color in brackets is kept (README images, #164); none means green.
        assert_eq!(markers[0].color, crate::MarkerColor::Red);
        assert_eq!(markers[1].color, crate::MarkerColor::Green);
        let modified = |name: &str| into.join(name).metadata().unwrap().modified().unwrap();
        assert!(modified("pick.a.mp4") < modified("wide.b.mov"));
        let mut left: Vec<_> = std::fs::read_dir(&clips)
            .unwrap()
            .map(|e| e.unwrap().file_name())
            .collect();
        left.sort();
        assert_eq!(left, ["a.mp4", "b.mov"]);
        assert_eq!(
            std::fs::read(clips.join("b.mov")).unwrap(),
            std::fs::read(&tiny).unwrap()
        );
        std::fs::remove_dir_all(&root).unwrap();
    }

    #[derive(Default)]
    struct Recorder {
        window: Mutex<Option<WindowGeometry>>,
        settings: Mutex<Option<AppSettings>>,
        session: Mutex<Option<FolderAndFile>>,
        playback: Mutex<Option<(std::path::PathBuf, std::time::Duration)>>,
        subtitle_choice: Mutex<Option<(std::path::PathBuf, crate::SubtitleFormat)>>,
    }

    impl AppStateStore for Recorder {
        fn get_last_session(&self) -> Option<FolderAndFile> {
            self.session.lock().unwrap().clone()
        }
        fn set_last_folder_and_file(&self, value: &FolderAndFile) {
            *self.session.lock().unwrap() = Some(value.clone());
        }
        fn set_window_state(&self, geometry: WindowGeometry) {
            *self.window.lock().unwrap() = Some(geometry);
        }
        fn set_app_settings(&self, settings: AppSettings) {
            *self.settings.lock().unwrap() = Some(settings);
        }
        fn set_playback_position(&self, clip: &Path, position: std::time::Duration) {
            *self.playback.lock().unwrap() = Some((clip.to_path_buf(), position));
        }
        fn set_subtitle_choice(&self, clip: &Path, choice: crate::SubtitleFormat) {
            *self.subtitle_choice.lock().unwrap() = Some((clip.to_path_buf(), choice));
        }
    }

    #[test]
    fn seeding_stores_the_window_settings_and_session() {
        let scenario = DemoScenario::parse(MINIMAL).unwrap();
        let store = Recorder::default();

        seed(
            &store,
            &scenario,
            Path::new("/f"),
            Path::new("/f/pick.a.mp4"),
            true,
            "ru",
        );

        let window = store.window.lock().unwrap().unwrap();
        assert_eq!(
            (window.x, window.y, window.width, window.height),
            (0.0, 0.0, 1920.0, 1009.0)
        );
        assert_eq!(
            (window.left_panel_width, window.folder_panel_width),
            (800.0, 400.0)
        );
        assert!(!window.is_maximized);
        let settings = store.settings.lock().unwrap().clone().unwrap();
        assert!(!settings.autoplay_video);
        assert!(settings.monochrome_tags);
        assert_eq!(settings.comment_storage, CommentStorage::TextFile);
        assert_eq!(settings.ui_language, "ru");
        assert_eq!(
            store.get_last_session(),
            Some(FolderAndFile::new("/f", Some("/f/pick.a.mp4")))
        );
        assert_eq!(*store.playback.lock().unwrap(), None, "nothing to resume");
    }

    #[test]
    fn a_scenario_can_open_its_clip_where_playback_stopped() {
        let text = MINIMAL.replace(
            "[[files]]",
            "resume = 41.5
[[files]]",
        );
        let scenario = DemoScenario::parse(&text).unwrap();
        let store = Recorder::default();
        seed(
            &store,
            &scenario,
            Path::new("/f"),
            Path::new("/f/pick.a.mp4"),
            false,
            "en",
        );
        assert_eq!(
            *store.playback.lock().unwrap(),
            Some((
                Path::new("/f/pick.a.mp4").to_path_buf(),
                std::time::Duration::from_millis(41_500)
            ))
        );
    }

    #[test]
    fn a_scenario_can_pick_the_subtitle_file_the_open_clip_shows() {
        let text = MINIMAL.replace(
            "[[files]]",
            "subtitle_choice = \"srt\"
[[files]]",
        );
        let scenario = DemoScenario::parse(&text).unwrap();
        let store = Recorder::default();
        seed(
            &store,
            &scenario,
            Path::new("/f"),
            Path::new("/f/pick.a.mp4"),
            false,
            "en",
        );
        assert_eq!(
            *store.subtitle_choice.lock().unwrap(),
            Some((
                Path::new("/f/pick.a.mp4").to_path_buf(),
                crate::SubtitleFormat::Srt
            ))
        );
        let bad = MINIMAL.replace("[[files]]", "subtitle_choice = \"vtt\"\n[[files]]");
        assert!(DemoScenario::parse(&bad).is_err());
    }

    #[test]
    fn recent_folders_are_checked_staged_and_seeded_newest_first() {
        let text = MINIMAL.replace(
            "[[files]]",
            r#"folder_name = "2026-09 Lisbon"
recent_menu = true
[[recent]]
folder = "Shoots/Porto"
minutes_ago = 30
[[recent]]
folder = "Drive/Wedding"
missing = true
minutes_ago = 3000
[[files]]"#,
        );
        let scenario = DemoScenario::parse(&text).unwrap();
        assert!(scenario.recent_menu);
        assert_eq!(scenario.recent.len(), 2);
        assert!(scenario.recent[1].missing);

        let root = std::env::temp_dir().join(format!("frename-demo-recent-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let clips = root.join("clips");
        std::fs::create_dir_all(&clips).unwrap();
        std::fs::write(clips.join("a.mp4"), b"video").unwrap();
        let staged = root.join("work").join("2026-09 Lisbon");
        stage(&scenario, &root, &staged).unwrap();
        let recent = root.join("work").join("recent");
        assert!(recent.join("Shoots").join("Porto").is_dir());
        assert!(
            !recent.join("Drive").exists(),
            "a missing folder is not made"
        );

        let store = crate::db::fake_app_storage::FakeAppStorage::new();
        seed(
            &store,
            &scenario,
            &staged,
            &staged.join("pick.a.mp4"),
            false,
            "en",
        );
        let listed = store.get_recent_folders();
        let names: Vec<_> = listed.iter().map(|e| e.name()).collect();
        assert_eq!(names, ["2026-09 Lisbon", "Porto", "Wedding"]);
        assert!(listed[1].opened_at_ms > listed[2].opened_at_ms);
        std::fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn a_recent_folder_must_be_a_plain_relative_path() {
        for bad in ["", "../x", "/x"] {
            let text = MINIMAL.replace(
                "[[files]]",
                &format!("[[recent]]\nfolder = {bad:?}\n[[files]]"),
            );
            assert!(DemoScenario::parse(&text).is_err(), "{bad:?}");
        }
    }
}
