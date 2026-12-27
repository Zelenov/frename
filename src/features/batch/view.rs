//! The batch panel (`docs/design/design-system.md` §13.6.1–13.6.4): its header, the action list,
//! and the chosen action's page with its button bar. While a job runs or its result is shown,
//! the job's page ([`super::job_view`]) takes the page's place; the header and the list stay.

use frename_core::{File, FileId};
use iced::widget::{column, container, responsive, row, Column};
use iced::{Alignment, Element, Length, Padding};

use crate::features::folder_workspace::Directory;
use crate::ui::badge::{badge, BadgeKind};
use crate::ui::icon_button::IconButton;
use crate::ui::icons::{spinner, Icon};
use crate::ui::tokens::*;
use crate::ui::tooltip::{self, Position, Tip};
use crate::ui::{button, form, layout, scroll, style, text};

use super::actions::Group;
pub use super::job_view::indicator;
use super::{job_view, Action, BatchState, Message};

/// The page's inset: 16 above and below, 24 at the sides.
pub(super) const PAGE_PADDING: Padding = Padding {
    top: SPACE_L,
    bottom: SPACE_L,
    left: SPACE_XL,
    right: SPACE_XL,
};

/// How the action list fits the panel's width (§13.9).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ListForm {
    /// Names, icons and badges beside the page.
    Full,
    /// Only the icons, their names in tooltips.
    Icons,
    /// A dropdown over the page.
    Dropdown,
}

impl ListForm {
    fn for_width(width: f32) -> Self {
        if width >= BATCH_PANEL_WIDTH {
            ListForm::Full
        } else if width >= BATCH_ICON_LIST_FROM {
            ListForm::Icons
        } else {
            ListForm::Dropdown
        }
    }

    /// How wide the page is in a panel `width` px wide with the list in this form.
    fn page_width(self, width: f32) -> f32 {
        match self {
            ListForm::Full => width - ACTION_LIST_WIDTH - LINE,
            ListForm::Icons => width - ACTION_LIST_ICONS_WIDTH - LINE,
            ListForm::Dropdown => width,
        }
    }
}

/// Whether the page of a panel `panel_width` px wide is under `BATCH_PAGE_NARROW_BELOW`, so its
/// button bar is stacked (§13.9).
fn page_is_narrow(panel_width: f32) -> bool {
    ListForm::for_width(panel_width).page_width(panel_width) < BATCH_PAGE_NARROW_BELOW
}

/// Render the batch panel. `directory` names the files of the job and lists the files the
/// panel can check; `spinner_frame` turns the loader of a run waiting to start.
pub fn view<'a>(
    state: &'a BatchState,
    directory: Option<&'a Directory>,
    spinner_frame: usize,
    waiting: Vec<(Action, FileId)>,
) -> Element<'a, Message> {
    let body = responsive(move |size| {
        let form = ListForm::for_width(size.width);
        let narrow = page_is_narrow(size.width);
        let page = match state.progress() {
            Some(progress) => job_view::view(state, progress, directory, waiting.clone(), narrow),
            None => action_page(state, directory, spinner_frame, narrow),
        };
        match form {
            ListForm::Full => row![action_list(state), layout::vertical_line(), page].into(),
            ListForm::Icons => row![icon_list(state), layout::vertical_line(), page].into(),
            ListForm::Dropdown => column![action_dropdown(state), page].into(),
        }
    });
    container(column![header(state), layout::horizontal_line(), body])
        .width(Length::Fill)
        .height(Length::Fill)
        .style(style::panel)
        .into()
}

/// "Batch actions", how many files are checked, and the way back to the open file.
fn header(state: &BatchState) -> Element<'_, Message> {
    let back = IconButton::new(Icon::X)
        .small()
        .tip(
            Tip::new(fl!("folder-controls-batch-back")).keys(&["Esc"]),
            Position::Left,
        )
        .on_press(Message::SetActive(false));
    // The title and the count take what the close button leaves (a `Fill` child is laid out
    // last), and the count goes under the title when both do not fit, instead of squeezing the
    // button (#545).
    let title = row![
        text::heading(fl!("batch-title")),
        text::secondary(fl!(
            "batch-checked-count",
            count = (state.checked_count() as i64)
        )),
    ]
    .spacing(SPACE_S)
    .align_y(Alignment::Center)
    .wrap();
    container(
        row![container(title).width(Length::Fill), back]
            .spacing(SPACE_S)
            .align_y(Alignment::Center),
    )
    .padding(Padding {
        top: BATCH_HEADER_PADDING_Y,
        bottom: BATCH_HEADER_PADDING_Y,
        left: SPACE_L,
        right: SPACE_S,
    })
    .width(Length::Fill)
    .align_y(Alignment::Center)
    .into()
}

/// The badge of a paid action's row: the service that bills it, or that its key is missing.
fn service_badge<'a>(state: &BatchState, action: Action) -> Option<Element<'a, Message>> {
    state.actions().service(action).map(|(name, key_missing)| {
        if key_missing {
            badge(BadgeKind::Warning, fl!("batch-no-key"))
        } else {
            badge(BadgeKind::Neutral, name)
        }
    })
}

/// Whether the badge of `action` reads "Soniox + Anthropic": only Prepare clips bills two services,
/// and a missing key is said in two words instead.
fn names_two_services(state: &BatchState, action: Action) -> bool {
    action == Action::PrepareClips && matches!(state.actions().service(action), Some((_, false)))
}

/// What picking `action` sends; nothing while a job runs (it keeps its selection).
fn select(state: &BatchState, action: Action) -> Option<Message> {
    (!state.is_running()).then_some(Message::SelectAction(action))
}

/// Every action, under its group's caption.
fn action_list(state: &BatchState) -> Element<'_, Message> {
    // No spacing: each item brings its own, clickable gap (`layout::nav_slot`).
    let mut list = Column::new();
    let mut group = None;
    for action in Action::ALL {
        if group != Some(action.group()) {
            let spaced = group.is_some();
            group = Some(action.group());
            list = list.push(group_caption(action.group(), spaced));
        }
        // The names of two services take the room of the action's own name (#787): under it.
        let badge = service_badge(state, action);
        let (trailing, below) = if names_two_services(state, action) {
            (None, badge)
        } else {
            (badge, None)
        };
        list = list.push(layout::nav_item_with(
            action.icon(),
            action.label(),
            action == state.action(),
            trailing,
            below,
            select(state, action),
        ));
    }
    container(scroll::vertical(list))
        .width(ACTION_LIST_WIDTH)
        .height(Length::Fill)
        .padding(SPACE_S)
        .into()
}

/// The action list folded to its icons; a line between groups, each name in its tooltip.
fn icon_list(state: &BatchState) -> Element<'_, Message> {
    let mut list = Column::new().align_x(Alignment::Center);
    let mut group = None;
    for action in Action::ALL {
        if group.is_some_and(|g| g != action.group()) {
            // The gap below it that the column's spacing used to put before the next item.
            list = list.push(container(layout::horizontal_line()).padding(Padding {
                top: SPACE_XS,
                bottom: SPACE_XS + layout::NAV_GAP,
                ..Padding::ZERO
            }));
        }
        group = Some(action.group());
        let tip = match state.actions().service(action) {
            Some((service, _)) => Tip::new(action.label()).detail(service),
            None => Tip::new(action.label()),
        };
        // The tip is on the slot, not the button: it stays across the gap to the next icon.
        let button = IconButton::new(action.icon())
            .latched(action == state.action())
            .on_press_maybe(select(state, action));
        list = list.push(tooltip::tip(layout::nav_slot(button), tip, Position::Right));
    }
    container(list)
        .width(ACTION_LIST_ICONS_WIDTH)
        .height(Length::Fill)
        .padding(Padding {
            top: SPACE_S,
            ..Padding::ZERO
        })
        .into()
}

/// The action list as a dropdown at the top of the page; the chosen action's name while a job
/// runs.
fn action_dropdown(state: &BatchState) -> Element<'_, Message> {
    let current: Element<'_, Message> = if state.is_running() {
        text::strong(state.action().label()).into()
    } else {
        form::dropdown(Action::ALL, Some(state.action()), Message::SelectAction)
            .width(Length::Fill)
            .into()
    };
    container(current)
        .padding(Padding {
            top: SPACE_S,
            bottom: 0.0,
            ..PAGE_PADDING
        })
        .width(Length::Fill)
        .into()
}

/// A group's caption; groups after the first get room above them.
fn group_caption<'a>(group: Group, spaced: bool) -> Element<'a, Message> {
    container(text::caption(group.label()))
        .padding(Padding {
            top: if spaced { SPACE_M } else { 0.0 },
            // The gap below it that the column's spacing used to put before the first item.
            bottom: SPACE_XS + layout::NAV_GAP,
            left: SPACE_S,
            right: 0.0,
        })
        .into()
}

/// A page's content, scrolled and no wider than a readable line.
pub(super) fn page_body<'a>(content: impl Into<Element<'a, Message>>) -> Element<'a, Message> {
    scroll::vertical(
        container(content)
            .max_width(PAGE_MAX_WIDTH + PAGE_PADDING.left + PAGE_PADDING.right)
            .padding(PAGE_PADDING),
    )
    .into()
}

/// The page, then the button bar, as every page of the panel has them. `lead` is on the bar's
/// left: a hint, or a hint with an icon before it. On a `narrow` page (under
/// `BATCH_PAGE_NARROW_BELOW`, §13.9) the lead gets its own line above the buttons, and the
/// buttons wrap instead of running past the edge (#545).
pub(super) fn with_button_bar<'a>(
    body: Element<'a, Message>,
    lead: Option<Element<'a, Message>>,
    buttons: impl IntoIterator<Item = Element<'a, Message>>,
    narrow: bool,
) -> Element<'a, Message> {
    let bar = if narrow {
        layout::button_bar_stacked(lead, buttons)
    } else {
        layout::button_bar_with(
            lead.unwrap_or_else(|| iced::widget::space().into()),
            buttons,
        )
    };
    column![container(body).height(Length::Fill), bar]
        .width(Length::Fill)
        .into()
}

/// The chosen action's page for the checked files, and its button bar: why Run is off (with
/// the button that fixes it) on the left, Run on the right.
fn action_page<'a>(
    state: &'a BatchState,
    directory: Option<&'a Directory>,
    spinner_frame: usize,
    narrow: bool,
) -> Element<'a, Message> {
    let checked: Vec<&File> = directory.map_or_else(Vec::new, |dir| {
        dir.all_files()
            .filter(|f| state.is_checked(f.id()))
            .collect()
    });
    let panel = state.actions().panel(state.action(), &checked);
    // Clip lengths still being read hold their files open, which a rename would fail on.
    let reading = state.actions().is_reading_files();
    let reason = if checked.is_empty() {
        Some(fl!("batch-reason-none-checked"))
    } else if reading && panel.reason.is_none() {
        Some(fl!("batch-reason-reading"))
    } else {
        panel.reason
    };
    let can_run = panel.ready && !reading && !state.is_running();
    let listed: Vec<FileId> = directory
        .map(|dir| dir.files_in_order().map(|f| f.id()).collect())
        .unwrap_or_default();
    let check_all = (checked.is_empty() && !listed.is_empty()).then(|| {
        button::secondary(fl!("batch-check-all", count = (listed.len() as i64)))
            .on_press(Message::CheckAll(listed))
            .into()
    });
    // Run was pressed while the open clip's marker descriptions still hold it: the job starts
    // once they let go, or Cancel gives up on it.
    if state.is_waiting_for_markers() {
        let cancel = button::secondary(fl!("batch-cancel"))
            .on_press(Message::Cancel)
            .into();
        let waiting = row![
            spinner(spinner_frame, ICON_S, TEXT_SECONDARY),
            text::secondary(fl!("markers-ai-stopping-for-batch")),
        ]
        .spacing(SPACE_XS)
        .align_y(Alignment::Center);
        return with_button_bar(
            page_body(panel.page.map(Message::Action)),
            Some(waiting.into()),
            [cancel],
            narrow,
        );
    }
    let run = button::primary(panel.run)
        .on_press_maybe(can_run.then_some(Message::Run))
        .into();
    with_button_bar(
        page_body(panel.page.map(Message::Action)),
        reason.map(|reason| text::secondary(reason).into()),
        check_all.into_iter().chain([run]),
        narrow,
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    /// #545: a page under `BATCH_PAGE_NARROW_BELOW` takes the narrow button bar (§13.9). The
    /// panel's 320 minimum always does; the full list leaves a page of 367 at 600, also narrow.
    #[test]
    fn a_page_under_440_is_narrow() {
        let narrow = page_is_narrow;
        assert!(narrow(320.0));
        assert!(narrow(439.0));
        assert!(narrow(BATCH_PANEL_WIDTH));
        assert!(!narrow(560.0));
        assert!(!narrow(ACTION_LIST_WIDTH + LINE + BATCH_PAGE_NARROW_BELOW));
    }

    #[test]
    fn the_action_list_folds_as_the_panel_narrows() {
        assert_eq!(ListForm::for_width(BATCH_PANEL_WIDTH), ListForm::Full);
        assert_eq!(
            ListForm::for_width(BATCH_PANEL_WIDTH - 1.0),
            ListForm::Icons
        );
        assert_eq!(ListForm::for_width(BATCH_ICON_LIST_FROM), ListForm::Icons);
        assert_eq!(
            ListForm::for_width(BATCH_ICON_LIST_FROM - 1.0),
            ListForm::Dropdown
        );
    }
}
