//! The job's page (`docs/design/design-system.md` §13.6.5, §13.6.7): while it runs, the progress
//! and the live figures with Cancel; once it has ended, one notice with the outcome, the
//! figures, what it cost, the files not done, and Run again / Close.

use frename_core::FileId;
use iced::widget::{column, container, mouse_area, progress_bar, responsive, row, Column};
use iced::{Alignment, Color, Element, Length, Padding};

use crate::features::folder_workspace::Directory;
use crate::ui::icons::spinner;
use crate::ui::layout::{self, NoticeKind};
use crate::ui::tokens::*;
use crate::ui::{button, scroll, style, text};

use super::actions::{describe_ai::duration_text, spend_line};
use super::page;
use super::state::Progress;
use super::view::{page_body, with_button_bar};
use super::{Action, BatchState, Message};

/// How a job ended, said once, in the result's notice.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Outcome {
    /// Every file finished and none failed.
    Done,
    /// The user cancelled it.
    Cancelled,
    /// An error stopped it (no credit, no connection): the reason.
    Stopped(String),
    /// It finished, but some files were not done.
    Problems,
}

impl Outcome {
    fn of(progress: &Progress, stopped: Option<&str>) -> Self {
        match stopped {
            Some(reason) => Outcome::Stopped(reason.to_string()),
            None if progress.cancelled && progress.finished < progress.total => Outcome::Cancelled,
            None if progress.failed > 0 => Outcome::Problems,
            None => Outcome::Done,
        }
    }

    fn kind(&self) -> NoticeKind {
        match self {
            Outcome::Done => NoticeKind::Success,
            Outcome::Cancelled => NoticeKind::Info,
            Outcome::Stopped(_) => NoticeKind::Error,
            Outcome::Problems => NoticeKind::Warning,
        }
    }

    /// The word after the action's name in the page's heading.
    fn state_word(&self) -> String {
        match self {
            Outcome::Done | Outcome::Problems => fl!("batch-job-finished"),
            Outcome::Cancelled | Outcome::Stopped(_) => fl!("batch-job-stopped"),
        }
    }
}

/// The job's page for `progress`.
pub fn view<'a>(
    state: &'a BatchState,
    progress: Progress,
    directory: Option<&'a Directory>,
    waiting: Vec<(Action, FileId)>,
    narrow: bool,
) -> Element<'a, Message> {
    let action = state.job_action().unwrap_or(state.action());
    if progress.running {
        running(state, action, progress, directory, waiting, narrow)
    } else {
        result(state, action, progress, directory, narrow)
    }
}

/// The action's name as the page's heading, with the job's state after it, or under it when
/// the page is too narrow for both (#545).
fn heading<'a>(action: Action, state_word: String) -> Element<'a, Message> {
    row![text::heading(action.label()), text::secondary(state_word)]
        .spacing(SPACE_S)
        .align_y(Alignment::Center)
        .wrap()
        .into()
}

/// The name of the file `id` in `directory`.
/// A clip's name on one line, as wide as the room it is given: a long one is cut with
/// `fit_mono` so it ends in "…" instead of being sliced mid-letter (ui-dev, #698).
fn one_line_name<'a, M: 'a>(name: String) -> Element<'a, M> {
    let fitted = responsive(move |size| {
        text::mono(text::fit_mono(&name, size.width).into_owned())
            .wrapping(iced::widget::text::Wrapping::None)
            .into()
    });
    // `responsive` fills what it is given: one line high, as the text was.
    container(fitted)
        .width(Length::Fill)
        .height(LINE_BODY)
        .into()
}

fn file_name(directory: Option<&Directory>, id: FileId) -> String {
    directory
        .and_then(|d| d.file_by_id(id))
        .and_then(|f| f.file_path().file_name())
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default()
}

/// The strip over the file list's toolbar while a job runs behind a closed panel (#249): the
/// action, how far it is, what it cost so far and the clip in work. A press brings the panel
/// back (`on_press`). `None` when no job runs or the panel is open.
pub fn indicator<'a, M: Clone + 'a>(
    state: &'a BatchState,
    directory: Option<&'a Directory>,
    spinner_frame: usize,
    waiting: usize,
    on_press: M,
) -> Option<Element<'a, M>> {
    if state.is_active() {
        return None;
    }
    let progress = state.progress().filter(|progress| progress.running)?;
    let action = state.job_action().unwrap_or(state.action());
    let (item_fraction, _) = state.item_now();
    let name = state
        .current()
        .map(|id| file_name(directory, id))
        .unwrap_or_default();
    let mut head = row![
        spinner(spinner_frame, ICON_M, TEXT_SECONDARY),
        text::strong(action.label()),
        text::secondary(fl!(
            "batch-progress-files",
            finished = (progress.finished as i64),
            total = (progress.total as i64)
        )),
    ]
    .spacing(SPACE_S)
    .align_y(Alignment::Center);
    if let Some(usage) = progress.usage {
        let spend = spend_line(state.job_ai_model(), usage);
        head = head.push(text::secondary(if progress.usage_unknown {
            format!("{} {spend}", fl!("batch-ai-at-least"))
        } else {
            spend
        }));
    }
    // What a click does, so the strip is found to be the way to Cancel; and the runs of one clip
    // waiting behind this job.
    let hint = if waiting > 0 {
        format!(
            "{} · {}",
            fl!("batch-indicator-waiting", count = (waiting as i64)),
            fl!("batch-indicator-hint")
        )
    } else {
        fl!("batch-indicator-hint")
    };
    let head = column![head, text::secondary(hint)].spacing(SPACE_XXS);
    let bar = progress_bar(
        0.0..=progress.total.max(1) as f32,
        progress.finished as f32 + item_fraction,
    )
    .girth(PROGRESS_HEIGHT)
    .style(style::progress);
    let name = one_line_name(name);
    let strip = container(column![head, bar, name].spacing(SPACE_XS))
        .padding([SPACE_S, SPACE_S])
        .width(iced::Length::Fill)
        .style(style::panel);
    Some(
        column![
            container(iced::widget::space())
                .width(iced::Length::Fill)
                .height(LINE)
                .style(style::divider),
            mouse_area(strip)
                .on_press(on_press)
                .interaction(iced::mouse::Interaction::Pointer),
        ]
        .into(),
    )
}

fn running<'a>(
    state: &'a BatchState,
    action: Action,
    progress: Progress,
    directory: Option<&'a Directory>,
    waiting: Vec<(Action, FileId)>,
    narrow: bool,
) -> Element<'a, Message> {
    let (item_fraction, step) = state.item_now();
    let time_left = match progress.time_left() {
        Some(left) => fl!("batch-time-left", time = duration_text(left.as_secs_f64())),
        None => fl!("batch-time-estimating"),
    };
    let files = text::strong(fl!(
        "batch-progress-files",
        finished = (progress.finished as i64),
        total = (progress.total as i64)
    ));
    let spent = text::secondary(fl!(
        "batch-time-spent",
        time = duration_text(progress.elapsed.as_secs_f64())
    ));
    // A narrow page (under 440, §13.9) puts the times under the count, wrapping, instead of
    // squeezing them a word a line beside it (#552).
    let counts: Element<'a, Message> = if narrow {
        column![
            files,
            row![text::secondary(time_left), spent]
                .spacing(SPACE_M)
                .wrap()
        ]
        .spacing(SPACE_XS)
        .into()
    } else {
        row![
            files,
            iced::widget::space::horizontal(),
            text::secondary(time_left),
            spent,
        ]
        .spacing(SPACE_M)
        .align_y(Alignment::Center)
        .into()
    };
    let bar = progress_bar(
        0.0..=progress.total.max(1) as f32,
        progress.finished as f32 + item_fraction,
    )
    .girth(PROGRESS_HEIGHT)
    .style(style::progress);
    let current = state.current().map(|id| file_name(directory, id));
    // A long name is cut at the page's edge, or where the step starts, ending in "…" (#698).
    let name = current.map(one_line_name);
    let step = (!step.is_empty()).then(|| text::secondary(step));
    // On a narrow page the step goes under the name, where it can wrap (#552). Beside it, the
    // name takes what the step leaves (a `Fill` child is laid out last), so a long name is cut
    // instead of squeezing the step (#562).
    let current: Element<'a, Message> = if narrow {
        Column::new().push(name).push(step).spacing(SPACE_XS).into()
    } else {
        row![].push(name).push(step).spacing(SPACE_S).into()
    };
    let body = column![
        heading(action, fl!("batch-job-running")),
        column![counts, bar, current].spacing(SPACE_S),
        figures(action, &progress),
    ]
    .push(waiting_runs(waiting, directory, narrow))
    .spacing(SPACE_XL);
    let cancel = if progress.cancelled {
        button::secondary(fl!("batch-stopping"))
    } else {
        button::secondary(fl!("batch-cancel")).on_press(Message::Cancel)
    };
    with_button_bar(
        page_body(body),
        Some(text::secondary(fl!("batch-runs-in-background")).into()),
        [cancel.into()],
        narrow,
    )
}

/// The runs of one clip waiting behind the job, each with a button that takes it out of the line.
/// On a narrow page the action and its button go on a line under the clip's name, which would
/// otherwise be squeezed to nothing (#563).
fn waiting_runs<'a>(
    waiting: Vec<(Action, FileId)>,
    directory: Option<&'a Directory>,
    narrow: bool,
) -> Option<Element<'a, Message>> {
    if waiting.is_empty() {
        return None;
    }
    let count = waiting.len();
    let rows = Column::with_children(waiting.into_iter().map(|(action, clip)| {
        let name = one_line_name(file_name(directory, clip));
        let label = text::secondary(action.label());
        let remove = button::secondary(fl!("batch-waiting-remove"))
            .on_press(Message::Withdraw(action, clip));
        if narrow {
            column![
                name,
                row![container(label).width(iced::Length::Fill), remove]
                    .spacing(SPACE_M)
                    .align_y(Alignment::Center)
            ]
            .spacing(SPACE_XS)
            .into()
        } else {
            row![name, label, remove]
                .spacing(SPACE_M)
                .align_y(Alignment::Center)
                .into()
        }
    }))
    .spacing(SPACE_S);
    Some(
        column![
            text::title(fl!("batch-waiting-title", count = (count as i64))),
            rows
        ]
        .spacing(SPACE_S)
        .into(),
    )
}

fn result<'a>(
    state: &'a BatchState,
    action: Action,
    progress: Progress,
    directory: Option<&'a Directory>,
    narrow: bool,
) -> Element<'a, Message> {
    let outcome = Outcome::of(&progress, state.stopped());
    let mut body = Column::new()
        .push(heading(action, outcome.state_word()))
        .push(notice(state, &outcome, &progress))
        .push(figures(action, &progress))
        .spacing(SPACE_XL);
    if let Some(usage) = progress.usage {
        let spend = spend_line(state.job_ai_model(), usage);
        let spend = if progress.usage_unknown {
            format!("{} {spend}", fl!("batch-ai-at-least"))
        } else {
            spend
        };
        body = body.push(page::plan([(fl!("batch-plan-cost"), spend)]));
    }
    if let Some(report) = state.report() {
        body = body.push(text::secondary(report));
    }
    body = body.push(files_not_done(state, action, &outcome, directory));
    body = body.push(files_written(state, action, directory));
    body = body.push(similar_footage(state, action));

    let retry = state.retryable();
    let again = (!retry.is_empty()).then(|| {
        button::secondary(fl!("batch-run-again", count = (retry.len() as i64)))
            .on_press(Message::Retry)
            .into()
    });
    let close = button::primary(fl!("batch-close"))
        .on_press(Message::CloseReport)
        .into();
    with_button_bar(
        page_body(body),
        None,
        again.into_iter().chain([close]),
        narrow,
    )
}

/// The one notice that says how the job ended, with the fix when there is one.
fn notice<'a>(state: &BatchState, outcome: &Outcome, progress: &Progress) -> Element<'a, Message> {
    let total = progress.total as i64;
    let (headline, detail) = match outcome {
        Outcome::Done => (
            fl!("batch-result-done", total = total),
            Some(fl!(
                "batch-result-done-detail",
                changed = (progress.done as i64),
                unchanged = (progress.skipped as i64)
            )),
        ),
        Outcome::Cancelled => (
            fl!(
                "batch-stopped",
                finished = (progress.finished as i64),
                total = total
            ),
            None,
        ),
        Outcome::Stopped(reason) => (reason.clone(), None),
        Outcome::Problems => (
            fl!(
                "batch-result-problems",
                failed = (progress.failed as i64),
                total = total
            ),
            None,
        ),
    };
    // Credit is added, and a key made, where the job's model is billed.
    let service = || match state.job_action().unwrap_or(state.action()) {
        Action::DescribeAi => Some(frename_core::ai::key_of(state.job_ai_model())),
        action => action.service(),
    };
    let fix = if state.out_of_credit() {
        service().map(|service| {
            button::secondary(fl!("batch-add-credit"))
                .on_press(Message::OpenBilling(service))
                .into()
        })
    } else if state.key_rejected() {
        service().map(|service| {
            button::secondary(fl!("settings-key-get"))
                .on_press(Message::OpenKeyPage(service))
                .into()
        })
    } else {
        None
    };
    layout::notice(outcome.kind(), headline, detail, fix)
}

/// The groups of similar footage a finished Prepare clips run found (clips that look like the
/// same shot), each with a button that checks exactly its clips, so another batch action can be
/// run on one group.
fn similar_footage<'a>(state: &'a BatchState, action: Action) -> Option<Element<'a, Message>> {
    if action != Action::PrepareClips {
        return None;
    }
    let mut groups: Vec<_> = state.actions().prepare_groups().iter().collect();
    if groups.is_empty() {
        return None;
    }
    groups.sort_by_key(|group| std::cmp::Reverse(group.files.len()));
    let rows = Column::with_children(groups.into_iter().take(SIMILAR_GROUPS_SHOWN).map(|group| {
        row![
            column![
                text::body(group.label.clone()),
                text::secondary(fl!(
                    "batch-prepare-group-clips",
                    count = (group.files.len() as i64)
                )),
            ]
            .spacing(SPACE_XXS)
            .width(iced::Length::Fill),
            button::secondary(fl!("batch-prepare-check-group"))
                .on_press(Message::CheckOnly(group.files.clone())),
        ]
        .spacing(SPACE_M)
        .align_y(Alignment::Center)
        .into()
    }))
    .spacing(SPACE_S);
    Some(
        column![
            text::title(fl!("batch-prepare-groups-title")),
            text::secondary(fl!("batch-prepare-groups-hint")),
            rows,
        ]
        .spacing(SPACE_S)
        .into(),
    )
}

/// How many groups of similar footage the result lists.
const SIMILAR_GROUPS_SHOWN: usize = 12;

/// Changed, unchanged, not done, and not reached when the job stopped early: a number over its
/// word each, "not done" in red only when there are some.
fn figures<'a>(action: Action, progress: &Progress) -> Element<'a, Message> {
    let not_done_color = if progress.failed > 0 { ERROR } else { TEXT };
    let mut figures = row![
        figure(progress.done, action.done_label(), TEXT),
        figure(progress.skipped, fl!("batch-figure-unchanged"), TEXT),
        figure(
            progress.failed,
            fl!("batch-figure-not-done"),
            not_done_color
        ),
    ]
    .spacing(SPACE_XXL);
    if !progress.running && progress.not_reached() > 0 {
        figures = figures.push(figure(
            progress.not_reached(),
            fl!("batch-figure-not-reached"),
            TEXT_SECONDARY,
        ));
    }
    // A narrow page takes the figures onto a second line instead of past its edge (#545).
    figures.wrap().vertical_spacing(SPACE_L).into()
}

fn figure<'a>(count: usize, word: String, color: Color) -> Element<'a, Message> {
    column![
        text::heading(count.to_string()).color(color),
        text::secondary(word)
    ]
    .into()
}

/// Whether the report lists the files `action` left alone with a reason next to the failed ones.
fn lists_skipped_reasons(action: Action) -> bool {
    matches!(action, Action::GenerateSubtitles | Action::ExportMarkers)
}

/// The files the job did not do, with why, as a table; for some actions also the files it left
/// alone with a reason. When every failure has the reason the notice already gives, only the
/// names are listed.
fn files_not_done<'a>(
    state: &'a BatchState,
    action: Action,
    outcome: &Outcome,
    directory: Option<&'a Directory>,
) -> Option<Element<'a, Message>> {
    let stop_reason = match outcome {
        Outcome::Stopped(reason) => Some(reason.as_str()),
        _ => None,
    };
    let failed = state.failed().into_iter().map(|(id, reason)| {
        let reason = reason.filter(|r| Some(*r) != stop_reason);
        (id, reason.map(str::to_string))
    });
    // Generating subtitles also says why each video it left alone got none, and exporting
    // markers which clip left its text file to another of the same name (#495).
    let listed = if lists_skipped_reasons(action) {
        state.skipped_with_reason()
    } else {
        Vec::new()
    };
    let rows: Vec<(FileId, Option<String>)> = failed
        .chain(
            listed
                .into_iter()
                .map(|(id, reason)| (id, Some(reason.to_string()))),
        )
        .collect();
    if rows.is_empty() {
        return None;
    }
    let with_reasons = rows.iter().any(|(_, reason)| reason.is_some());
    let caption = match action {
        Action::GenerateSubtitles => fl!("batch-failed-subtitles"),
        _ => fl!("batch-files-not-done"),
    };
    let title = row![
        text::title(caption),
        iced::widget::space::horizontal(),
        button::link(fl!("batch-open-log")).on_press(Message::OpenLog),
    ]
    .align_y(Alignment::Center);
    let header = with_reasons.then(|| {
        table_row(
            text::caption(fl!("batch-table-file")).into(),
            Some(text::caption(fl!("batch-table-why")).into()),
        )
    });
    let lines = Column::with_children(rows.into_iter().map(|(id, reason)| {
        table_row(
            // A file name has no spaces: it breaks inside the word rather than run past its cell.
            text::mono(file_name(directory, id))
                .color(TEXT)
                .wrapping(iced::widget::text::Wrapping::WordOrGlyph)
                .into(),
            with_reasons.then(|| text::body(reason.unwrap_or_default()).into()),
        )
    }));
    let shown = FAILED_ROWS_SHOWN * TABLE_ROW_HEIGHT;
    let table = column![]
        .push(header)
        .push(container(scroll::vertical(lines)).max_height(shown));
    Some(column![title, table].spacing(SPACE_S).into())
}

/// The videos that got something worth listing and what, when the action says: the subtitle
/// files written (a Premiere transcript), the duplicate markers merged away, or why a clip's
/// description file was not written, as a table.
fn files_written<'a>(
    state: &'a BatchState,
    action: Action,
    directory: Option<&'a Directory>,
) -> Option<Element<'a, Message>> {
    let (title, caption, written) = match action {
        Action::GenerateSubtitles => (
            fl!("batch-written-subtitles"),
            fl!("batch-table-written"),
            state.done_with_reason(),
        ),
        Action::MarkersComment => (
            fl!("batch-merged-markers"),
            fl!("batch-table-merged"),
            state.done_with_reason(),
        ),
        Action::DescribeAi | Action::PrepareClips => (
            fl!("batch-describe-files-not-written"),
            fl!("batch-table-why"),
            state.done_with_note(),
        ),
        _ => return None,
    };
    if written.is_empty() {
        return None;
    }
    let header = table_row(
        text::caption(fl!("batch-table-file")).into(),
        Some(text::caption(caption).into()),
    );
    let lines = Column::with_children(written.into_iter().map(|(id, files)| {
        table_row(
            text::mono(file_name(directory, id))
                .color(TEXT)
                .wrapping(iced::widget::text::Wrapping::WordOrGlyph)
                .into(),
            Some(text::mono(files.to_string()).into()),
        )
    }));
    let shown = FAILED_ROWS_SHOWN * TABLE_ROW_HEIGHT;
    let table = column![]
        .push(header)
        .push(container(scroll::vertical(lines)).max_height(shown));
    Some(column![text::title(title), table].spacing(SPACE_S).into())
}

/// A row of the table: the file name, then why, with a line under it.
fn table_row<'a>(
    name: Element<'a, Message>,
    why: Option<Element<'a, Message>>,
) -> Element<'a, Message> {
    let cells = row![container(name).width(Length::FillPortion(2)).clip(true)]
        .push(why.map(|why| container(why).width(Length::FillPortion(3)).clip(true)))
        .spacing(SPACE_S)
        .padding(Padding {
            top: SPACE_TIGHT,
            bottom: SPACE_TIGHT,
            left: SPACE_S,
            right: SPACE_S,
        });
    column![cells, layout::horizontal_line()].into()
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use super::*;

    fn progress(finished: usize, failed: usize, cancelled: bool) -> Progress {
        Progress {
            total: 12,
            finished,
            done: finished - failed,
            skipped: 0,
            failed,
            running: false,
            cancelled,
            usage: None,
            usage_unknown: false,
            elapsed: Duration::from_secs(60),
        }
    }

    #[test]
    fn the_outcome_is_said_once_by_what_ended_the_job() {
        assert_eq!(Outcome::of(&progress(12, 0, false), None), Outcome::Done);
        assert_eq!(
            Outcome::of(&progress(12, 3, false), None),
            Outcome::Problems
        );
        assert_eq!(Outcome::of(&progress(7, 0, true), None), Outcome::Cancelled);
        assert_eq!(
            Outcome::of(&progress(1, 1, false), Some("Stopped: no credit.")),
            Outcome::Stopped("Stopped: no credit.".to_string())
        );
    }

    /// #495: a clip that Export markers left to another of the same name says why in the
    /// report, as a video Generate subtitles left alone does.
    #[test]
    fn export_markers_lists_the_clips_it_left_alone_with_their_reason() {
        assert!(lists_skipped_reasons(Action::GenerateSubtitles));
        assert!(lists_skipped_reasons(Action::ExportMarkers));
        assert!(!lists_skipped_reasons(Action::FixTags));
    }

    #[test]
    fn a_cancel_after_the_last_file_is_still_done() {
        assert_eq!(Outcome::of(&progress(12, 0, true), None), Outcome::Done);
    }

    #[test]
    fn each_outcome_has_its_own_notice() {
        let kinds = [
            Outcome::Done.kind(),
            Outcome::Cancelled.kind(),
            Outcome::Stopped(String::new()).kind(),
            Outcome::Problems.kind(),
        ];
        for (i, kind) in kinds.iter().enumerate() {
            assert!(kinds[i + 1..].iter().all(|other| other != kind));
        }
    }
}
