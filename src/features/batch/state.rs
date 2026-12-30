//! State for batch mode: the checked files, the chosen action, and the job running it.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use clipscribe::AiUsage;
use frename_core::{File, FileId, FileSnapshot};

use super::actions::{generate_subtitles, Actions};
use super::{Action, Message, Operation};

/// The key prefix of Prepare clips' options in another action's saved record
/// ([`BatchState::last_run`]).
const PREPARE_PREFIX: &str = "prepare.";

/// How far the file in work is, told by its operation from the worker thread. Only slow
/// operations (AI descriptions) tell; the others finish before anyone could look.
#[derive(Debug, Default)]
pub struct ItemProgress(Mutex<ItemStep>);

#[derive(Debug, Clone, Default)]
struct ItemStep {
    fraction: f32,
    label: String,
    /// A step of unknown length: when it began, the fraction it heads for and how long it
    /// usually takes.
    creep: Option<(Instant, f32, Duration)>,
    /// A label shown instead of `label` until the instant, then `label` again.
    note: Option<(String, Instant)>,
    /// The part of the file's bar this step may fill, for an item made of steps (from, to).
    window: Option<(f32, f32)>,
}

impl ItemProgress {
    /// The file is `fraction` (0..=1) done, doing `label`.
    pub fn set(&self, fraction: f32, label: impl Into<String>) {
        if let Ok(mut step) = self.0.lock() {
            *step = ItemStep {
                fraction,
                label: label.into(),
                creep: None,
                note: None,
                window: step.window,
            };
        }
    }

    /// The file is `fraction` done and waits for a step that usually takes `usual`: the bar
    /// creeps toward `to` meanwhile, slowing down so it never gets there before the answer.
    pub fn creep(&self, fraction: f32, to: f32, usual: Duration, label: impl Into<String>) {
        if let Ok(mut step) = self.0.lock() {
            *step = ItemStep {
                fraction,
                label: label.into(),
                creep: Some((Instant::now(), to, usual)),
                note: None,
                window: step.window,
            };
        }
    }

    /// From now on the steps' own 0..=1 fill only `from..=to` of the file's bar: an item made of
    /// several steps (Prepare clips) gives each its share. The bar stays where it was.
    pub fn window(&self, from: f32, to: f32) {
        if let Ok(mut step) = self.0.lock() {
            step.window = Some((from, to));
            step.fraction = 0.0;
            step.creep = None;
            step.note = None;
        }
    }

    /// Say `label` for `hold`, without moving the bar; after that the label from `set` or
    /// `creep` shows again. For a wait of known length inside a step.
    pub fn note(&self, label: impl Into<String>, hold: Duration) {
        if let Ok(mut step) = self.0.lock() {
            step.note = Some((label.into(), Instant::now() + hold));
        }
    }

    /// How far the file is now (0..=1), and what it is doing.
    pub fn now(&self) -> (f32, String) {
        let Ok(step) = self.0.lock() else {
            return (0.0, String::new());
        };
        let fraction = match step.creep {
            Some((since, to, usual)) => {
                let t = since.elapsed().as_secs_f32() / usual.as_secs_f32().max(0.1);
                step.fraction + (to - step.fraction) * (1.0 - (-t).exp())
            }
            None => step.fraction,
        };
        let label = match &step.note {
            Some((note, until)) if Instant::now() < *until => note.clone(),
            _ => step.label.clone(),
        };
        let fraction = fraction.clamp(0.0, 1.0);
        let fraction = step
            .window
            .map_or(fraction, |(from, to)| from + fraction * (to - from));
        (fraction, label)
    }
}

/// Where one file of a job stands.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ItemStatus {
    /// Not reached yet; after a cancel, never reached.
    Pending,
    Running,
    /// Changed.
    Done,
    /// Nothing to do for this file.
    Skipped,
    /// Could not be done; the reason is in the failed list when the action gives one, and in
    /// the log.
    Failed,
}

/// What an operation did to one file.
#[derive(Debug, Clone)]
pub struct ItemResult {
    /// `Pending` when the file was left before it was done (a cancel reached it).
    pub status: ItemStatus,
    /// The file's path and snapshot afterwards, when the operation touched it.
    pub update: Option<(PathBuf, FileSnapshot)>,
    /// Why the file failed, shown after its name in the failed list.
    pub reason: Option<String>,
    /// What the AI requests for this file cost, summed into the job's spend.
    pub usage: Option<AiUsage>,
    /// A request for this file may have been billed without saying what it cost (it timed
    /// out), so the job's spend is a lower bound.
    pub usage_unknown: bool,
    /// Stop the job after this file, leaving the rest not reached, with this summary line.
    pub stop_job: Option<String>,
    /// Stop the job with this summary line once [`REPEATS_THAT_STOP`] files in a row end with
    /// it (e.g. the network is gone), instead of failing every file left the same way.
    pub stop_if_repeated: Option<String>,
    /// The service's account has no credit left: the report offers to add some.
    pub out_of_credit: bool,
    /// The service rejected the API key: the report offers the page where a key is made.
    pub key_rejected: bool,
    /// What the report says about a file that was done all the same: its description file
    /// (`clip.describe.json`) was not written, and why (#388).
    pub note: Option<String>,
}

/// How many files in a row may fail the same way before the job stops.
pub const REPEATS_THAT_STOP: usize = 3;

impl ItemResult {
    pub fn new(status: ItemStatus, update: Option<(PathBuf, FileSnapshot)>) -> Self {
        Self {
            status,
            update,
            reason: None,
            usage: None,
            usage_unknown: false,
            stop_job: None,
            stop_if_repeated: None,
            out_of_credit: false,
            key_rejected: false,
            note: None,
        }
    }

    /// A failure with the reason the failed list shows.
    pub fn failed(reason: impl Into<String>) -> Self {
        Self {
            reason: Some(reason.into()),
            ..Self::new(ItemStatus::Failed, None)
        }
    }
}

/// One run of an operation over the files checked when it started.
#[derive(Debug, Clone)]
struct Job {
    operation: Operation,
    /// Files in the order they are processed.
    order: Vec<FileId>,
    statuses: HashMap<FileId, ItemStatus>,
    /// Index into `order` of the next file to start.
    next: usize,
    cancelled: bool,
    /// Set together with `cancelled`, for the file in work to see.
    cancel: Arc<AtomicBool>,
    /// How far the file in work is.
    item: Arc<ItemProgress>,
    /// Why failed files failed, when their action said.
    reasons: HashMap<FileId, String>,
    /// What the report says about files done all the same (see [`ItemResult::note`]).
    notes: HashMap<FileId, String>,
    /// What the job's AI requests cost so far; `None` when it made none.
    usage: Option<AiUsage>,
    /// Some request may have been billed without reporting its cost.
    usage_unknown: bool,
    /// Why a file stopped the job, if one did.
    stopped: Option<String>,
    /// The last files' repeated failure and how many in a row ended with it.
    repeated: Option<(String, usize)>,
    /// A file failed because the AI account has no credit left.
    out_of_credit: bool,
    /// A file failed because the service rejected the API key.
    key_rejected: bool,
    /// False once the job has finished or stopped; the report stays until it is closed.
    running: bool,
    /// When it started, and when it ended: the time it took and the time left.
    started: Instant,
    ended: Option<Instant>,
    /// Files whose check changed after the job: the list shows their check box again, while
    /// the report still counts them.
    dismissed: HashSet<FileId>,
}

impl Job {
    fn count(&self, status: ItemStatus) -> usize {
        self.statuses.values().filter(|s| **s == status).count()
    }
}

/// How far a job is, for the job panel.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Progress {
    pub total: usize,
    /// Files finished, whatever their outcome.
    pub finished: usize,
    pub done: usize,
    pub skipped: usize,
    pub failed: usize,
    pub running: bool,
    pub cancelled: bool,
    /// What the job's AI requests cost so far; `None` when it made none.
    pub usage: Option<AiUsage>,
    /// `usage` is a lower bound: some request did not report its cost.
    pub usage_unknown: bool,
    /// Time spent so far, or in all once it ended.
    pub elapsed: Duration,
}

impl Progress {
    /// Files not reached: the job stopped before them.
    pub fn not_reached(&self) -> usize {
        self.total - self.finished
    }

    /// About how long the rest takes, from the pace of the files finished so far; `None` until
    /// two files are finished, since the first one alone says little.
    pub fn time_left(&self) -> Option<Duration> {
        if self.finished < 2 || !self.running {
            return None;
        }
        let per_file = self.elapsed / self.finished as u32;
        Some(per_file * self.not_reached() as u32)
    }
}

/// Batch mode state.
#[derive(Debug, Clone)]
pub struct BatchState {
    active: bool,
    action: Action,
    /// The options of every action.
    actions: Actions,
    checked: HashSet<FileId>,
    job: Option<Job>,
    /// Run was pressed while the open clip's marker requests still hold it: the job starts once
    /// they let go (the workspace knows), unless it is cancelled first.
    waiting_for_markers: bool,
    /// The finished job Retry was pressed for, until the next job starts (see
    /// [`Operation::retrying`]). Given up as a run waiting for the markers is.
    retried: Option<Operation>,
    /// A run of one clip has borrowed the selection (`borrow_for_one`): the action reads what it
    /// needs for that clip as if its panel were shown.
    borrowed: bool,
}

impl Default for BatchState {
    fn default() -> Self {
        Self {
            active: false,
            action: Action::MoveComments,
            actions: Actions::default(),
            checked: HashSet::new(),
            job: None,
            waiting_for_markers: false,
            retried: None,
            borrowed: false,
        }
    }
}

impl BatchState {
    /// Apply a message. `Run` is started by the workspace through [`Self::start`].
    pub fn update(&mut self, message: Message) {
        // Nothing changes under a running job but its own cancel, showing or hiding its panel,
        // and what background reads bring in (clip lengths, the key's state).
        // A run waiting for the open clip's marker requests is given up by anything but an
        // option change and Run itself: leaving batch mode, Cancel, another action, other files.
        if !matches!(message, Message::Action(_) | Message::Run) {
            self.waiting_for_markers = false;
            if !matches!(message, Message::WaitForMarkers) {
                self.retried = None;
            }
        }
        let background = matches!(&message, Message::Action(m) if m.applies_while_running());
        // Showing or hiding the panel is the editor's own business: the job goes on behind it
        // (#249).
        let panel = matches!(message, Message::SetActive(_));
        if self.is_running() && !matches!(message, Message::Cancel) && !background && !panel {
            return;
        }
        match message {
            Message::SetActive(active) => {
                // Files may have been renamed or got subtitles outside batch mode.
                if active && !self.active && !self.is_running() {
                    self.actions.generate_subtitles_mut().invalidate_plan();
                }
                self.active = active;
            }
            Message::SelectAction(action) => {
                // Picking another action after a job leaves its result, as Close does.
                if !self.is_running() {
                    self.job = None;
                }
                self.action = action;
            }
            Message::Action(message) => self.actions.update(message),
            Message::Prepare { operation, files } => {
                self.action = operation.action();
                self.actions.prepare(operation);
                self.active = true;
                self.job = None;
                self.checked = files.into_iter().collect();
            }
            Message::Toggle(id) => {
                self.dismiss([id]);
                if !self.checked.remove(&id) {
                    self.checked.insert(id);
                }
            }
            Message::CheckOnly(ids) => {
                self.dismiss(
                    self.checked
                        .iter()
                        .copied()
                        .chain(ids.iter().copied())
                        .collect::<Vec<_>>(),
                );
                self.checked = ids.into_iter().collect();
            }
            Message::CheckAll(ids) => {
                self.dismiss(ids.iter().copied());
                self.checked.extend(ids);
            }
            Message::CheckNone => {
                self.dismiss(self.checked.clone());
                self.checked.clear();
            }
            Message::Invert(ids) => {
                self.dismiss(ids.iter().copied());
                for id in ids {
                    if !self.checked.remove(&id) {
                        self.checked.insert(id);
                    }
                }
            }
            Message::Cancel => {
                if let Some(job) = self.job.as_mut() {
                    job.cancelled = true;
                    job.cancel.store(true, Ordering::Relaxed);
                }
            }
            Message::CloseReport => self.job = None,
            // Cleared above, with every message that gives the wait up.
            Message::StopWaiting => {}
            Message::WaitForMarkers => self.waiting_for_markers = true,
            Message::Run
            | Message::Retry
            | Message::Withdraw(..)
            | Message::OpenLog
            | Message::OpenBilling(_)
            | Message::OpenKeyPage(_) => {}
        }
    }

    /// Preselect the last action run (#65) and restore its options; an id no action has (e.g. an
    /// action removed since) is left as the default (the first action), its options ignored.
    pub fn restore_last_run(&mut self, run: frename_core::BatchRun) {
        let Some(action) = Action::from_id(&run.action) else {
            return;
        };
        self.action = action;
        self.actions.restore(action, &run.options);
        // Prepare clips' own choices, and the clips it did not reach, ride along with any other
        // action's record (`last_run`).
        if action != Action::PrepareClips {
            let prepare: Vec<(String, String)> = run
                .options
                .iter()
                .filter_map(|(key, value)| {
                    let key = key.strip_prefix(PREPARE_PREFIX)?;
                    Some((key.to_string(), value.clone()))
                })
                .collect();
            if !prepare.is_empty() {
                self.actions.restore(Action::PrepareClips, &prepare);
            }
        }
    }

    /// The record of a run of `action` to keep for the next start: its options, and Prepare
    /// clips' own under [`PREPARE_PREFIX`] when it is another action. The record is one row, so
    /// without them any other run would forget the clips Prepare clips did not reach (#505).
    pub fn last_run(&self, action: Action) -> frename_core::BatchRun {
        let mut options = self.actions.persist(action);
        if action != Action::PrepareClips {
            options.extend(
                self.actions
                    .persist(Action::PrepareClips)
                    .into_iter()
                    .map(|(key, value)| (format!("{PREPARE_PREFIX}{key}"), value)),
            );
        }
        frename_core::BatchRun {
            action: action.id().to_string(),
            options,
        }
    }

    /// Start the selected action on `files` (the checked ones, in list order). Returns false
    /// when there is nothing to run: no files, an action that is not available, or a job
    /// already running.
    pub fn start(&mut self, files: Vec<FileId>) -> bool {
        let Some(operation) = self.operation().filter(|_| {
            !files.is_empty() && !self.is_running() && !self.actions.is_reading_files()
        }) else {
            return false;
        };
        let operation = match self.retried.take() {
            Some(job) => operation.retrying(job),
            None => operation,
        };
        let statuses = files.iter().map(|id| (*id, ItemStatus::Pending)).collect();
        self.job = Some(Job {
            operation,
            order: files,
            statuses,
            next: 0,
            cancelled: false,
            cancel: Arc::new(AtomicBool::new(false)),
            item: Arc::default(),
            reasons: HashMap::new(),
            notes: HashMap::new(),
            usage: None,
            usage_unknown: false,
            stopped: None,
            out_of_credit: false,
            key_rejected: false,
            repeated: None,
            running: true,
            started: Instant::now(),
            ended: None,
            dismissed: HashSet::new(),
        });
        true
    }

    /// Mark the next file running and return it with the operation and the cancel flag it
    /// checks, or end the job when it is cancelled, stopped, or has no files left (`None`).
    pub fn begin_next(&mut self) -> Option<(FileId, Operation, Arc<AtomicBool>)> {
        let job = self.job.as_mut().filter(|job| job.running)?;
        // A clip withdrawn from the line (`withdraw`) is passed over.
        while job
            .order
            .get(job.next)
            .is_some_and(|id| job.statuses.get(id) != Some(&ItemStatus::Pending))
        {
            job.next += 1;
        }
        let Some(id) = job
            .order
            .get(job.next)
            .copied()
            .filter(|_| !job.cancelled && job.stopped.is_none())
        else {
            job.running = false;
            job.ended = Some(Instant::now());
            // The job may have written subtitles: the plan is made again.
            self.actions.generate_subtitles_mut().invalidate_plan();
            let job = self.job.as_mut()?;
            if let Some(report) = job.operation.log_report() {
                log::info!("batch: {}: {report}", job.operation.action().log_id());
            }
            if let Some(usage) = job.usage {
                let model = job.operation.ai_model();
                log::info!(
                    "batch: {} spent ${:.2} ({})",
                    job.operation.action().log_id(),
                    model.cost_usd(usage),
                    model.label
                );
            }
            return None;
        };
        job.next += 1;
        job.statuses.insert(id, ItemStatus::Running);
        job.item = Arc::default();
        Some((id, job.operation.clone(), job.cancel.clone()))
    }

    /// A clip was renamed while the job runs (the editor saved a tag change on one it has not
    /// reached): what the action keeps by path follows it.
    pub fn path_changed(&self, old: &Path, new: &Path) {
        if let Some(job) = self.job.as_ref().filter(|job| job.running) {
            job.operation.path_changed(old, new);
        }
    }

    /// Take a clip the running job has not reached out of its line: it is left alone (counted as
    /// unchanged). False when it is not waiting in the job (done, in work, or not part of it).
    pub fn withdraw(&mut self, id: FileId) -> bool {
        let Some(job) = self.job.as_mut().filter(|job| job.running) else {
            return false;
        };
        if job.statuses.get(&id) != Some(&ItemStatus::Pending) {
            return false;
        }
        job.statuses.insert(id, ItemStatus::Skipped);
        true
    }

    /// Where the file in work tells how far it is; handed to its operation.
    pub fn item_progress(&self) -> Option<Arc<ItemProgress>> {
        self.job.as_ref().map(|job| job.item.clone())
    }

    /// How far the file in work is (0..=1), and what it is doing, when its operation tells.
    pub fn item_now(&self) -> (f32, String) {
        self.job
            .as_ref()
            .filter(|job| job.running)
            .map_or((0.0, String::new()), |job| job.item.now())
    }

    /// Record how a file of the running job went.
    pub fn finish(&mut self, id: FileId, result: &ItemResult) {
        let Some(job) = self.job.as_mut() else {
            return;
        };
        job.statuses.insert(id, result.status);
        if let Some(reason) = result.reason.clone() {
            job.reasons.insert(id, reason);
        }
        if let Some(note) = result.note.clone() {
            job.notes.insert(id, note);
        }
        if let Some(usage) = result.usage {
            *job.usage.get_or_insert_with(AiUsage::default) += usage;
        }
        if result.usage_unknown {
            job.usage.get_or_insert_with(AiUsage::default);
            job.usage_unknown = true;
        }
        if let Some(stop) = result.stop_job.clone() {
            job.stopped = Some(stop);
        }
        job.out_of_credit |= result.out_of_credit;
        job.key_rejected |= result.key_rejected;
        job.repeated = match (job.repeated.take(), result.stop_if_repeated.clone()) {
            (Some((last, n)), Some(stop)) if last == stop => Some((stop, n + 1)),
            (_, Some(stop)) => Some((stop, 1)),
            (_, None) => None,
        };
        if let Some((stop, n)) = &job.repeated {
            if *n >= REPEATS_THAT_STOP && job.stopped.is_none() {
                job.stopped = Some(stop.clone());
            }
        }
    }

    /// Why a file stopped the current job, if one did.
    pub fn stopped(&self) -> Option<&str> {
        self.job.as_ref().and_then(|job| job.stopped.as_deref())
    }

    /// Files of the finished job that failed or were not reached, in job order: what Retry
    /// runs again. Empty while the job runs.
    pub fn retryable(&self) -> Vec<FileId> {
        self.job
            .as_ref()
            .filter(|job| !job.running)
            .map_or_else(Vec::new, |job| {
                job.order
                    .iter()
                    .copied()
                    .filter(|id| {
                        matches!(
                            job.statuses.get(id),
                            Some(ItemStatus::Failed | ItemStatus::Pending)
                        )
                    })
                    .collect()
            })
    }

    /// Check only the files Retry runs again, with the finished job's action selected, and
    /// close its report. False when there is nothing to retry.
    pub fn prepare_retry(&mut self) -> bool {
        let files = self.retryable();
        let Some(job) = self.job.take().filter(|_| !files.is_empty()) else {
            return false;
        };
        self.action = job.operation.action();
        self.retried = Some(job.operation);
        self.checked = files.into_iter().collect();
        true
    }

    /// The model the current job's AI requests go to.
    pub fn job_ai_model(&self) -> clipscribe::Model {
        self.job
            .as_ref()
            .map(|job| job.operation.ai_model())
            .unwrap_or_default()
    }

    /// Whether a file of the current job failed because the AI account has no credit left.
    pub fn out_of_credit(&self) -> bool {
        self.job.as_ref().is_some_and(|job| job.out_of_credit)
    }

    /// Whether a file of the current job failed because the service rejected the API key.
    pub fn key_rejected(&self) -> bool {
        self.job.as_ref().is_some_and(|job| job.key_rejected)
    }

    /// Show the check boxes of `ids` again instead of their outcome in the finished job.
    fn dismiss(&mut self, ids: impl IntoIterator<Item = FileId>) {
        if let Some(job) = self.job.as_mut() {
            job.dismissed.extend(ids);
        }
    }

    /// Forget the checks and the job: they belong to the folder that was open.
    pub fn reset_files(&mut self) {
        self.checked.clear();
        self.job = None;
        self.borrowed = false;
        self.actions.describe_ai_mut().reset_files();
        self.actions.generate_subtitles_mut().invalidate_plan();
    }

    /// What "Generate subtitles" needs worked out in the background while its panel is shown
    /// for `checked` (in list order): its plan, the price, whether a key is saved. Each is
    /// marked as asked for.
    pub fn subtitle_reads(&mut self, checked: &[&File]) -> generate_subtitles::Reads {
        if !(self.active || self.borrowed)
            || !self.actions.reads_subtitles(self.action)
            || self.is_running()
        {
            return generate_subtitles::Reads::default();
        }
        self.actions.generate_subtitles_mut().reads(checked)
    }

    /// What "Describe with AI" needs read from disk while its panel is shown for `checked`: the
    /// videos whose length is not known or asked for yet, and whether the key's state still has
    /// to be read. Both are marked as asked for.
    pub fn describe_ai_reads<'a>(
        &mut self,
        checked: impl Iterator<Item = &'a File>,
    ) -> (Vec<(FileId, PathBuf)>, bool) {
        if !(self.active || self.borrowed) || !self.actions.reads_clips(self.action) {
            return (Vec::new(), false);
        }
        let options = self.actions.describe_ai_mut();
        (options.missing_probes(checked), options.request_key_state())
    }

    /// Whether Run waits for the open clip's marker requests to let go of it.
    pub fn is_waiting_for_markers(&self) -> bool {
        self.waiting_for_markers
    }

    /// The open folder's own tags, which "Describe with AI" may suggest from.
    pub fn set_folder_tags(&mut self, tags: Vec<String>) {
        self.actions.set_folder_tags(tags);
    }

    /// The next "Describe with AI" run is (or is not) a "Suggest tags" of the open clip (#250).
    pub fn request_tags(&mut self, on: bool) {
        self.actions.request_tags(on);
    }

    /// Whether the right half shows the batch panel instead of the open file.
    pub fn is_active(&self) -> bool {
        self.active
    }

    /// Whether a job is running. The folder stays locked (no other folder opens) and the clip in
    /// work is busy; the rest of the app works on (#249).
    pub fn is_running(&self) -> bool {
        self.job.as_ref().is_some_and(|job| job.running)
    }

    pub fn action(&self) -> Action {
        self.action
    }

    /// The notes for the AI of the folder just opened, from its `.frename` (#310).
    pub fn set_ai_notes(&mut self, notes: &str) {
        self.actions.describe_ai_mut().set_folder_notes(notes);
    }

    /// A run took the one-off line of "Describe with AI": it is spent.
    pub fn clear_ai_one_off(&mut self) {
        self.actions.describe_ai_mut().clear_one_off();
    }

    /// The options of every action, for the selected action's panel.
    pub fn actions(&self) -> &Actions {
        &self.actions
    }

    /// What the selected action would do with its options; `None` when it cannot run.
    pub fn operation(&self) -> Option<Operation> {
        self.actions.operation(self.action)
    }

    pub fn is_checked(&self, id: FileId) -> bool {
        self.checked.contains(&id)
    }

    /// Select `action` and check only `file`, as a run of one clip needs; what the panel had
    /// selected and checked is returned, to be put back with [`Self::restore_selection`]. A
    /// finished job's result is kept until the next job replaces it. Does nothing while a job runs.
    pub fn borrow_for_one(
        &mut self,
        action: Action,
        file: FileId,
    ) -> Option<(Action, HashSet<FileId>)> {
        if self.is_running() {
            return None;
        }
        self.borrowed = true;
        let action = std::mem::replace(&mut self.action, action);
        Some((
            action,
            std::mem::replace(&mut self.checked, HashSet::from([file])),
        ))
    }

    /// Put the action and the checks back as they were. Not a message: it works while a job
    /// runs, which the checks of the panel do not.
    pub fn restore_selection(&mut self, (action, checked): (Action, HashSet<FileId>)) {
        self.action = action;
        self.checked = checked;
        self.borrowed = false;
    }

    pub fn checked_count(&self) -> usize {
        self.checked.len()
    }

    /// Where a file stands in the current job, if it is part of one and its check has not
    /// changed since.
    pub fn status(&self, id: FileId) -> Option<ItemStatus> {
        let job = self
            .job
            .as_ref()
            .filter(|job| !job.dismissed.contains(&id))?;
        job.statuses.get(&id).copied()
    }

    /// The file the job is working on.
    pub fn current(&self) -> Option<FileId> {
        let job = self.job.as_ref().filter(|job| job.running)?;
        job.order
            .iter()
            .copied()
            .find(|id| job.statuses.get(id) == Some(&ItemStatus::Running))
    }

    /// Files of the current job that failed, in job order, with the reason when their action
    /// gave one.
    pub fn failed(&self) -> Vec<(FileId, Option<&str>)> {
        self.job.as_ref().map_or_else(Vec::new, |job| {
            job.order
                .iter()
                .copied()
                .filter(|id| job.statuses.get(id) == Some(&ItemStatus::Failed))
                .map(|id| (id, job.reasons.get(&id).map(String::as_str)))
                .collect()
        })
    }

    /// Files of the current job that were left alone for a reason (e.g. "no speech"), in job
    /// order: the subtitle action lists them with the failed ones.
    pub fn skipped_with_reason(&self) -> Vec<(FileId, &str)> {
        self.job.as_ref().map_or_else(Vec::new, |job| {
            job.order
                .iter()
                .copied()
                .filter(|id| job.statuses.get(id) == Some(&ItemStatus::Skipped))
                .filter_map(|id| job.reasons.get(&id).map(|r| (id, r.as_str())))
                .collect()
        })
    }

    /// Files of the current job that were done with a note (see [`ItemResult::note`]), in job
    /// order.
    pub fn done_with_note(&self) -> Vec<(FileId, &str)> {
        self.job.as_ref().map_or_else(Vec::new, |job| {
            job.order
                .iter()
                .copied()
                .filter(|id| job.statuses.get(id) == Some(&ItemStatus::Done))
                .filter_map(|id| job.notes.get(&id).map(|n| (id, n.as_str())))
                .collect()
        })
    }

    /// Files of the current job that were done and say what they got (e.g. the subtitle files
    /// written), in job order.
    pub fn done_with_reason(&self) -> Vec<(FileId, &str)> {
        self.job.as_ref().map_or_else(Vec::new, |job| {
            job.order
                .iter()
                .copied()
                .filter(|id| job.statuses.get(id) == Some(&ItemStatus::Done))
                .filter_map(|id| job.reasons.get(&id).map(|r| (id, r.as_str())))
                .collect()
        })
    }

    /// The clips of the finished job it never reached (it stopped or was cancelled first), in job
    /// order. Empty while it runs.
    pub fn not_reached(&self) -> Vec<FileId> {
        self.job
            .as_ref()
            .filter(|job| !job.running)
            .map_or_else(Vec::new, |job| {
                job.order
                    .iter()
                    .copied()
                    .filter(|id| job.statuses.get(id) == Some(&ItemStatus::Pending))
                    .collect()
            })
    }

    /// The clips of the current job, in the order it takes them.
    pub fn job_files(&self) -> Vec<FileId> {
        self.job
            .as_ref()
            .map_or_else(Vec::new, |job| job.order.clone())
    }

    /// The operation of the current job, as it was started.
    pub fn job_operation(&self) -> Option<&Operation> {
        self.job.as_ref().map(|job| &job.operation)
    }

    /// Forget the groups of the last Prepare clips run: a new run starts.
    pub fn forget_prepare_groups(&mut self) {
        self.actions.clear_prepare_groups();
    }

    /// Tell Prepare clips which clips the last run left, and how many of them the open folder has.
    pub fn set_prepare_left(&mut self, names: Vec<String>, folder: &Path, found: usize) {
        self.actions.set_prepare_left(names, folder, found);
    }

    /// How many of the clips the last run left the open folder has.
    pub fn set_prepare_left_found(&mut self, found: usize) {
        self.actions.set_prepare_left_found(found);
    }

    /// The action of the current job, which the report's wording follows.
    pub fn job_action(&self) -> Option<Action> {
        self.job.as_ref().map(|job| job.operation.action())
    }

    /// The current job's own summary line (e.g. what it spent), when it has one.
    pub fn report(&self) -> Option<String> {
        self.job.as_ref().and_then(|job| job.operation.report())
    }

    /// How far the current job is; `None` without one.
    pub fn progress(&self) -> Option<Progress> {
        let job = self.job.as_ref()?;
        let done = job.count(ItemStatus::Done);
        let skipped = job.count(ItemStatus::Skipped);
        let failed = job.count(ItemStatus::Failed);
        Some(Progress {
            total: job.order.len(),
            finished: done + skipped + failed,
            done,
            skipped,
            failed,
            running: job.running,
            cancelled: job.cancelled,
            usage: job.usage,
            usage_unknown: job.usage_unknown,
            elapsed: job.ended.unwrap_or_else(Instant::now) - job.started,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use frename_core::{CommentStorage, InOutStorage};

    fn ids(n: usize) -> Vec<FileId> {
        (0..n)
            .map(|i| {
                frename_core::File::from_path(
                    format!("C:/none/{i}.mp4"),
                    std::time::SystemTime::UNIX_EPOCH,
                )
                .id()
            })
            .collect()
    }

    /// Another action's run after a Prepare clips run that stopped keeps what Prepare clips
    /// needs at the next start: the clips it did not reach, and its cap (#505).
    #[test]
    fn another_runs_record_keeps_the_clips_prepare_clips_did_not_reach() {
        let folder = Path::new("C:/clips");
        let mut batch = BatchState::default();
        batch.update(Message::Action(super::super::ActionMessage::PrepareClips(
            super::super::actions::pipeline::Message::SetCap("1.50".into()),
        )));
        batch.set_prepare_left(vec!["b.mp4".into(), "c.mp4".into()], folder, 2);
        let record = batch.last_run(Action::FixTags);
        assert_eq!(record.action, Action::FixTags.id());

        let mut restarted = BatchState::default();
        restarted.restore_last_run(record);
        assert_eq!(restarted.action(), Action::FixTags);
        assert_eq!(restarted.actions().prepare_left(folder), ["b.mp4", "c.mp4"]);
        let saved = restarted.actions().persist(Action::PrepareClips);
        assert!(saved.contains(&("cap".to_string(), "1.50".to_string())));

        // Prepare clips' own record is as before, without a prefix.
        let own = batch.last_run(Action::PrepareClips);
        assert!(own
            .options
            .iter()
            .all(|(key, _)| !key.starts_with(PREPARE_PREFIX)));
    }

    fn done() -> ItemResult {
        ItemResult::new(ItemStatus::Done, None)
    }

    fn state() -> BatchState {
        let mut state = BatchState::default();
        state.update(Message::Prepare {
            operation: Operation::MoveComments(CommentStorage::InVideo),
            files: Vec::new(),
        });
        state.update(Message::SetActive(false));
        state
    }

    #[test]
    fn restoring_a_known_last_run_preselects_it_and_its_options() {
        let mut batch = BatchState::default();
        batch.restore_last_run(frename_core::BatchRun {
            action: "move_in_out".to_string(),
            options: vec![("to".to_string(), "comment".to_string())],
        });
        assert_eq!(batch.action(), Action::MoveInOut);
        assert_eq!(
            batch.operation(),
            Some(Operation::MoveInOut(InOutStorage::Comment))
        );
    }

    #[test]
    fn restoring_an_unknown_action_id_leaves_the_default_action() {
        let mut batch = BatchState::default();
        batch.restore_last_run(frename_core::BatchRun {
            action: "an-action-removed-since".to_string(),
            options: vec![("to".to_string(), "comment".to_string())],
        });
        assert_eq!(batch.action(), Action::MoveComments, "the first action");
    }

    #[test]
    fn checks_toggle_add_and_invert() {
        let files = ids(3);
        let mut batch = state();
        batch.update(Message::Toggle(files[0]));
        assert!(batch.is_checked(files[0]));
        batch.update(Message::Invert(files.clone()));
        assert!(!batch.is_checked(files[0]));
        assert_eq!(batch.checked_count(), 2);
        batch.update(Message::CheckAll(files.clone()));
        assert_eq!(batch.checked_count(), 3);
        batch.update(Message::CheckNone);
        assert_eq!(batch.checked_count(), 0);
    }

    #[test]
    fn a_job_runs_its_files_in_order_and_stops_after_a_cancel() {
        let files = ids(3);
        let mut batch = state();
        assert!(batch.start(files.clone()));
        assert!(!batch.start(files.clone()), "one job at a time");

        let (first, operation, cancel) = batch.begin_next().expect("first file");
        assert_eq!(
            (first, operation),
            (files[0], Operation::MoveComments(CommentStorage::InVideo))
        );
        assert_eq!(batch.current(), Some(files[0]));
        batch.finish(first, &done());

        batch.update(Message::Toggle(files[0]));
        assert!(
            !batch.is_checked(files[0]),
            "checks are locked while running"
        );

        batch.update(Message::Cancel);
        assert!(
            cancel.load(Ordering::Relaxed),
            "the file in work sees the cancel"
        );
        assert!(
            batch.begin_next().is_none(),
            "cancelled before the second file"
        );
        assert!(!batch.is_running());
        let progress = batch.progress().expect("report");
        assert_eq!(
            (progress.finished, progress.done, progress.total),
            (1, 1, 3)
        );
        assert_eq!(batch.status(files[1]), Some(ItemStatus::Pending));

        batch.update(Message::CloseReport);
        assert!(batch.progress().is_none());
    }

    #[test]
    fn the_panel_closes_under_a_running_job_and_a_strip_shows_the_job() {
        let strip = |batch: &BatchState| {
            super::super::job_view::indicator::<()>(batch, None, 0, 0, ()).is_some()
        };
        let mut batch = state();
        batch.update(Message::SetActive(true));
        assert!(batch.start(ids(1)));
        assert!(!strip(&batch), "the panel shows the job itself");

        batch.update(Message::SetActive(false));
        assert!(!batch.is_active());
        assert!(batch.is_running(), "the job goes on behind the panel");
        assert!(strip(&batch));

        let (id, _, _) = batch.begin_next().expect("the file");
        batch.finish(id, &ItemResult::new(ItemStatus::Done, None));
        assert!(batch.begin_next().is_none());
        assert!(!strip(&batch), "nothing runs any more");
    }

    /// A run of one clip has no panel, yet its action reads what it needs (the key, the plan, the
    /// clip's length) for that clip, and gives the selection back after.
    #[test]
    fn a_run_of_one_clip_reads_what_it_needs_without_the_panel() {
        let files = ids(2);
        let video =
            frename_core::File::from_path("C:/none/0.mp4", std::time::SystemTime::UNIX_EPOCH);
        let mut batch = state();
        batch.update(Message::SelectAction(Action::Rotate));
        batch.update(Message::CheckAll(vec![files[1]]));
        assert!(!batch.is_active());
        assert!(!batch.subtitle_reads(&[&video]).key_state);

        let saved = batch
            .borrow_for_one(Action::GenerateSubtitles, video.id())
            .expect("idle");
        assert!(batch.is_checked(video.id()));
        assert!(!batch.is_checked(files[1]));
        let reads = batch.subtitle_reads(&[&video]);
        assert!(reads.key_state, "the key is asked for");
        assert!(reads.plan.is_some(), "the plan is worked out");

        batch.restore_selection(saved);
        assert_eq!(batch.action(), Action::Rotate);
        assert!(batch.is_checked(files[1]));
        assert!(!batch.is_checked(video.id()));
    }

    #[test]
    fn picking_an_action_after_a_job_leaves_its_result() {
        let files = ids(1);
        let mut batch = state();
        batch.start(files);
        let (id, _, _) = batch.begin_next().expect("the file");
        batch.finish(id, &ItemResult::new(ItemStatus::Done, None));
        assert!(batch.begin_next().is_none());
        assert!(batch.progress().is_some(), "the result shows");
        batch.update(Message::SelectAction(Action::FixTags));
        assert!(batch.progress().is_none());
        assert_eq!(batch.action(), Action::FixTags);
    }

    #[test]
    fn a_job_ends_after_its_last_file() {
        let files = ids(1);
        let mut batch = state();
        batch.start(files.clone());
        let (id, _, _) = batch.begin_next().expect("the file");
        batch.finish(id, &ItemResult::new(ItemStatus::Failed, None));
        assert!(batch.begin_next().is_none());
        assert_eq!(batch.failed(), vec![(files[0], None)]);
    }

    #[test]
    fn unchecking_a_finished_file_shows_its_check_box_again_and_keeps_the_report() {
        let files = ids(2);
        let mut batch = state();
        batch.update(Message::CheckAll(files.clone()));
        batch.start(files.clone());
        for _ in 0..2 {
            let (id, _, _) = batch.begin_next().expect("a file");
            batch.finish(id, &done());
        }
        assert!(batch.begin_next().is_none());

        batch.update(Message::Toggle(files[0]));
        assert!(!batch.is_checked(files[0]));
        assert_eq!(batch.status(files[0]), None, "check box shown again");
        assert_eq!(batch.status(files[1]), Some(ItemStatus::Done));
        assert_eq!(
            batch.progress().map(|p| p.done),
            Some(2),
            "the report still counts it"
        );
    }

    #[test]
    fn every_action_runs_and_none_runs_without_files() {
        let mut batch = state();
        assert!(!batch.start(Vec::new()), "nothing checked");
        for action in Action::ALL {
            batch.update(Message::SelectAction(action));
            if matches!(action, Action::GenerateSubtitles | Action::PrepareClips) {
                // Waits for its plan, key and price.
                assert_eq!(batch.operation(), None);
                continue;
            }
            assert_eq!(batch.operation().map(|op| op.action()), Some(action));
        }
        batch.update(Message::SelectAction(Action::FixTags));
        assert!(batch.start(ids(2)));
    }

    #[test]
    fn tagging_commented_videos_runs_with_the_default_tag() {
        let mut batch = state();
        batch.update(Message::SelectAction(Action::TagCommented));
        assert_eq!(batch.operation(), Some(Operation::TagCommented));
        assert!(batch.start(ids(1)));
    }

    #[test]
    fn prepare_checks_the_files_and_sets_up_the_action() {
        let files = ids(2);
        let mut batch = state();
        batch.update(Message::Prepare {
            operation: Operation::MoveInOut(InOutStorage::InVideo),
            files: files.clone(),
        });
        assert!(batch.is_active());
        assert_eq!(
            batch.operation(),
            Some(Operation::MoveInOut(InOutStorage::InVideo))
        );
        assert_eq!(batch.checked_count(), 2);
    }

    #[test]
    fn a_failed_files_reason_is_kept_and_usage_is_summed() {
        let files = ids(3);
        let mut batch = state();
        batch.start(files.clone());
        let usage = AiUsage {
            input_tokens: 1000,
            output_tokens: 100,
        };
        let (id, _, _) = batch.begin_next().expect("first");
        batch.finish(
            id,
            &ItemResult {
                usage: Some(usage),
                ..ItemResult::failed("Network error")
            },
        );
        let (id, _, _) = batch.begin_next().expect("second");
        batch.update(Message::Cancel);
        batch.finish(
            id,
            &ItemResult {
                usage: Some(usage),
                ..done()
            },
        );
        assert!(batch.begin_next().is_none());
        assert_eq!(batch.failed(), vec![(files[0], Some("Network error"))]);
        let progress = batch.progress().expect("report");
        assert_eq!(
            progress.usage,
            Some(AiUsage {
                input_tokens: 2000,
                output_tokens: 200
            }),
            "usage counts after a cancel too"
        );
    }

    #[test]
    fn a_file_can_stop_the_job_and_leave_the_rest_not_reached() {
        let files = ids(3);
        let mut batch = state();
        batch.start(files.clone());
        let (id, _, _) = batch.begin_next().expect("first");
        batch.finish(
            id,
            &ItemResult {
                stop_job: Some("Stopped: the key was rejected.".to_string()),
                ..ItemResult::failed("Anthropic rejected the key")
            },
        );
        assert!(batch.begin_next().is_none());
        assert_eq!(batch.stopped(), Some("Stopped: the key was rejected."));
        assert_eq!(batch.status(files[1]), Some(ItemStatus::Pending));
        assert_eq!(batch.status(files[2]), Some(ItemStatus::Pending));
    }

    #[test]
    fn a_file_out_of_credit_makes_the_report_offer_to_add_some() {
        let files = ids(2);
        let mut batch = state();
        batch.start(files.clone());
        let (id, _, _) = batch.begin_next().expect("first");
        batch.finish(id, &ItemResult::failed("Network error"));
        assert!(!batch.out_of_credit());
        let (id, _, _) = batch.begin_next().expect("second");
        batch.finish(
            id,
            &ItemResult {
                out_of_credit: true,
                ..ItemResult::failed("The Anthropic account has no credit left")
            },
        );
        assert!(batch.out_of_credit());
        assert!(batch.begin_next().is_none());
        batch.update(Message::CloseReport);
        assert!(!batch.out_of_credit(), "gone with the report");
    }

    #[test]
    fn a_rejected_key_makes_the_report_offer_the_page_to_make_one() {
        let mut batch = state();
        batch.start(ids(1));
        let (id, _, _) = batch.begin_next().expect("first");
        assert!(!batch.key_rejected());
        batch.finish(
            id,
            &ItemResult {
                key_rejected: true,
                ..ItemResult::failed("Gemini rejected the key")
            },
        );
        assert!(batch.key_rejected());
        assert!(!batch.out_of_credit(), "a different fix");
        assert!(batch.begin_next().is_none());
        batch.update(Message::CloseReport);
        assert!(!batch.key_rejected(), "gone with the report");
    }

    #[test]
    fn checking_only_some_clips_replaces_the_checks_and_clears_their_old_results() {
        let files = ids(4);
        let mut batch = state();
        batch.start(files.clone());
        let (id, _, _) = batch.begin_next().expect("first");
        batch.finish(id, &ItemResult::new(ItemStatus::Done, None));
        while let Some((id, _, _)) = batch.begin_next() {
            batch.finish(id, &ItemResult::new(ItemStatus::Done, None));
        }
        batch.update(Message::CheckAll(files[..2].to_vec()));
        batch.update(Message::CheckOnly(files[2..].to_vec()));
        assert!(!batch.is_checked(files[0]) && !batch.is_checked(files[1]));
        assert!(batch.is_checked(files[2]) && batch.is_checked(files[3]));
        assert_eq!(batch.status(files[0]), None, "the old result is gone");
    }

    #[test]
    fn a_withdrawn_clip_is_skipped_and_the_job_moves_on_or_ends() {
        let files = ids(3);
        let mut batch = state();
        batch.start(files.clone());
        let (first, _, _) = batch.begin_next().expect("first");
        assert!(!batch.withdraw(first), "the clip in work stays");
        assert!(batch.withdraw(files[1]), "a waiting clip comes out");
        assert!(!batch.withdraw(files[1]), "only once");
        batch.finish(first, &ItemResult::new(ItemStatus::Done, None));
        let (next, _, _) = batch.begin_next().expect("the third");
        assert_eq!(next, files[2], "the withdrawn clip is skipped");
        assert_eq!(batch.status(files[1]), Some(ItemStatus::Skipped));
        batch.finish(next, &ItemResult::new(ItemStatus::Done, None));
        assert!(batch.begin_next().is_none(), "the job ends");

        // Withdrawing the last waiting clip ends the job after the one in work.
        let mut batch = state();
        batch.start(files.clone());
        let (first, _, _) = batch.begin_next().expect("first");
        assert!(batch.withdraw(files[1]) && batch.withdraw(files[2]));
        batch.finish(first, &ItemResult::new(ItemStatus::Done, None));
        assert!(batch.begin_next().is_none());
    }

    #[test]
    fn retry_checks_only_the_files_that_failed_or_were_not_reached() {
        let files = ids(4);
        let mut batch = state();
        batch.start(files.clone());
        let (id, _, _) = batch.begin_next().expect("first");
        batch.finish(id, &ItemResult::new(ItemStatus::Done, None));
        assert!(batch.retryable().is_empty(), "not while it runs");
        let (id, _, _) = batch.begin_next().expect("second");
        batch.finish(
            id,
            &ItemResult {
                stop_job: Some("Stopped: the Anthropic account has no credit left.".to_string()),
                ..ItemResult::failed("The Anthropic account has no credit left")
            },
        );
        assert!(batch.begin_next().is_none());
        assert_eq!(batch.retryable(), files[1..].to_vec());

        assert!(batch.prepare_retry());
        assert!(batch.progress().is_none(), "the report closes");
        assert!(!batch.is_checked(files[0]));
        assert!(files[1..].iter().all(|id| batch.is_checked(*id)));
        assert!(!batch.prepare_retry(), "nothing left to retry");
    }

    /// Of two clips of one name the first keeps `A001.markers.txt` (#495), also when the job was
    /// cancelled before the second and Retry runs the rest.
    #[test]
    fn retry_does_not_write_over_the_markers_text_of_the_cancelled_run() {
        let dir = frename_core::test_support::fresh_dir("export-markers-retry");
        let clip = |name: &str, start_ms: u64, marker: &str| {
            let path = dir.join(name);
            let fixture = Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("crates/frename-core/tests/fixtures/tiny.mov");
            std::fs::copy(fixture, &path).expect("copy fixture");
            let mut marker_at = frename_core::Marker::new(start_ms);
            marker_at.name = marker.to_string();
            frename_core::FileTagger::save_markers(&path, &[marker_at], &HashSet::new())
                .expect("markers");
            path
        };
        let paths = [
            clip("A001.mov", 1_000, "Original"),
            clip("A001.mp4", 2_000, "Proxy"),
        ];
        let files = ids(2);
        let mut batch = BatchState::default();
        batch.update(Message::SelectAction(Action::ExportMarkers));
        let run_next = |batch: &mut BatchState, path: &Path| {
            let (id, operation, cancel) = batch.begin_next().expect("a file");
            let result = operation.run(path, &cancel, &ItemProgress::default());
            batch.finish(id, &result);
            result
        };

        assert!(batch.start(files.clone()));
        let first = run_next(&mut batch, &paths[0]);
        assert_eq!(first.status, ItemStatus::Done);
        batch.update(Message::Cancel);
        assert!(batch.begin_next().is_none());

        assert_eq!(batch.retryable(), files[1..].to_vec());
        assert!(batch.prepare_retry());
        assert!(batch.start(files[1..].to_vec()));
        let second = run_next(&mut batch, &paths[1]);
        assert_eq!(second.status, ItemStatus::Skipped, "{:?}", second.reason);
        assert!(batch.begin_next().is_none());
        let text = std::fs::read_to_string(dir.join("A001.markers.txt")).expect("text");
        assert_eq!(text.replace("\r\n", "\n"), "0:01 — Original\n");

        // A new run writes the text again, as before.
        assert!(batch.start(files[1..].to_vec()));
        let again = run_next(&mut batch, &paths[1]);
        assert_eq!(again.status, ItemStatus::Done);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn a_files_progress_creeps_toward_its_target_without_reaching_it() {
        let item = ItemProgress::default();
        item.set(0.25, "frame 3 of 12");
        assert_eq!(item.now(), (0.25, "frame 3 of 12".to_string()));
        item.creep(0.5, 0.9, Duration::from_millis(20), "waiting for Claude");
        std::thread::sleep(Duration::from_millis(30));
        let (fraction, label) = item.now();
        assert!(fraction > 0.5 && fraction < 0.9, "{fraction}");
        assert_eq!(label, "waiting for Claude");
    }

    #[test]
    fn a_note_replaces_the_label_for_its_time_only() {
        let item = ItemProgress::default();
        item.set(0.4, "waiting for Claude");
        item.note("retrying in 8 s (rate limit)", Duration::from_secs(60));
        assert_eq!(
            item.now(),
            (0.4, "retrying in 8 s (rate limit)".to_string())
        );
        item.note("retrying", Duration::ZERO);
        assert_eq!(item.now().1, "waiting for Claude", "the wait is over");
        item.note("retrying", Duration::from_secs(60));
        item.set(0.5, "saving");
        assert_eq!(item.now().1, "saving", "a new step drops the note");
    }

    #[test]
    fn a_file_left_by_a_cancel_stays_not_reached() {
        let files = ids(2);
        let mut batch = state();
        batch.start(files.clone());
        let (id, _, _) = batch.begin_next().expect("first");
        batch.update(Message::Cancel);
        batch.finish(id, &ItemResult::new(ItemStatus::Pending, None));
        assert!(batch.begin_next().is_none());
        assert_eq!(batch.progress().map(|p| p.finished), Some(0));
    }

    #[test]
    fn the_same_failure_three_times_in_a_row_stops_the_job() {
        let files = ids(6);
        let mut batch = state();
        batch.start(files.clone());
        let offline = || ItemResult {
            stop_if_repeated: Some("Stopped: no connection.".to_string()),
            ..ItemResult::failed("Network error")
        };
        for result in [offline(), offline(), done(), offline(), offline()] {
            let (id, _, _) = batch.begin_next().expect("a file");
            batch.finish(id, &result);
        }
        assert!(
            batch.stopped().is_none(),
            "a success in between resets the count"
        );
        let (id, _, _) = batch.begin_next().expect("the sixth file");
        batch.finish(id, &offline());
        assert!(batch.begin_next().is_none());
        assert_eq!(batch.stopped(), Some("Stopped: no connection."));
    }

    #[test]
    fn the_time_left_follows_the_pace_once_two_files_are_done() {
        let progress = Progress {
            total: 12,
            finished: 1,
            done: 1,
            skipped: 0,
            failed: 0,
            running: true,
            cancelled: false,
            usage: None,
            usage_unknown: false,
            elapsed: Duration::from_secs(20),
        };
        assert_eq!(progress.time_left(), None, "one file says little");
        let two = Progress {
            finished: 2,
            ..progress
        };
        assert_eq!(two.time_left(), Some(Duration::from_secs(100)));
        assert_eq!(two.not_reached(), 10);
        let ended = Progress {
            running: false,
            ..two
        };
        assert_eq!(ended.time_left(), None);
    }
}
