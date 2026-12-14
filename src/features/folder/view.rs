//! UI for the file list (`docs/design/design-system.md` §13.4, §13.6.2, §13.7). Only this module
//! knows the list is scrollable and how rows look; the workspace passes the data in
//! [`ListProps`].

use std::collections::HashMap;

use frename_core::{FileId, Marker, TagColorMapping};
use iced::widget::{column, container, row, space, stack, Column};
use iced::{Alignment, Element, Length, Padding};

use crate::features::batch::BatchState;
use crate::features::folder_workspace::Directory;
use crate::ui::button;
use crate::ui::empty;
use crate::ui::icons::{icon, spinner, Icon};
use crate::ui::palette::TagPalette;
use crate::ui::tokens::*;
use crate::ui::tooltip::{self, Position};
use crate::ui::{form, scroll, style, text};
use crate::widgets::bounds_reporter::BoundsReporter;
use crate::widgets::search_bar::{self, SearchBar, FILE_SEARCH_BAR_INPUT_ID};

use super::row::{self as file_row, RowState};
use super::{filter, InlineRename, Message, FOLDER_LIST_SCROLLABLE_ID};

/// What the file list shows.
/// `'m` is the colour mapping's borrow, which only lasts while the rows are built.
pub struct ListProps<'a, 'm> {
    pub directory: Option<&'a Directory>,
    /// A folder is being opened.
    pub loading: bool,
    pub tag_color_mapping: &'m TagColorMapping,
    pub tag_palette: TagPalette,
    pub rename: Option<&'a InlineRename>,
    /// The app's spinner clock.
    pub spinner_frame: usize,
    /// The batch state while batch mode is on: rows get the check column.
    pub batch: Option<&'a BatchState>,
    /// The file a running job works on, also with batch mode off: its row is marked.
    pub busy: Option<FileId>,
    /// Files whose markers could not be written.
    pub markers_not_saved: &'a HashMap<FileId, Vec<Marker>>,
    /// The filter menu is open over the list.
    pub filter_menu_open: bool,
    /// The list's width, which the names are fitted to.
    pub width: f32,
}

/// The inset of the lock line and the batch header, level with the rows' content.
const STRIP_PADDING: Padding = Padding {
    top: 0.0,
    bottom: 0.0,
    left: SPACE_S,
    right: SPACE_S,
};

/// Render the file list: the lock line while a job runs, the search bar, the rows (or what is
/// missing), and the batch header under them in batch mode.
pub fn view<'a>(props: ListProps<'a, '_>) -> Element<'a, Message> {
    let body = match props.directory {
        _ if props.loading => opening(props.spinner_frame),
        None => space().into(),
        Some(dir) => list(&props, dir),
    };
    let mut top = Column::new();
    let locked_by = props.batch.filter(|b| b.is_running());
    if let Some(batch) = locked_by {
        top = top.push(lock_line(batch));
    }
    if let Some(dir) = props.directory.filter(|_| !props.loading) {
        top = top.push(search(dir, props.filter_menu_open));
        top = top.push(searching_comments(dir));
    }
    // The batch header goes under the rows, over the toolbar: the rows above it keep their place
    // on screen when batch mode turns on or off (#682). It comes last in the column, so the list
    // keeps its place in the widget tree and with it its scroll position.
    let header = props
        .directory
        .filter(|_| !props.loading)
        .zip(props.batch)
        .map(|(dir, batch)| batch_header(dir, batch, locked_by.is_some(), props.width));
    // The filter menu floats over the rows. The layers are always there (a space when the menu
    // is closed), so the list keeps its place in the widget tree and its scroll position.
    let menu: Element<'a, Message> = match props.directory {
        Some(dir) if props.filter_menu_open && !props.loading => filter::menu(dir),
        _ => space().into(),
    };
    // The rows' height, for scrolling the open file into view: the header and the lines over
    // the list change it without a scroll report (#694). Only while the rows' area is shown:
    // the spinner of a folder opening fills the search bar's and the header's room too.
    let height: Element<'a, Message> = if props.directory.is_some() && !props.loading {
        BoundsReporter::new(|bounds| Message::ListHeight(bounds.height))
            .passive()
            .into()
    } else {
        space().into()
    };
    container(column![top, stack![body, menu, height]].push(header))
        .width(Length::Fill)
        .height(Length::Fill)
        .style(style::panel)
        .into()
}

/// The rows, or why there are none.
fn list<'a>(props: &ListProps<'a, '_>, dir: &'a Directory) -> Element<'a, Message> {
    if dir.is_empty() {
        return empty::pane(
            Icon::FolderX,
            fl!("folder-empty-title"),
            Some(fl!("folder-empty-line")),
            Some(
                button::secondary(fl!("folder-open-another"))
                    .on_press(Message::OpenFolder)
                    .into(),
            ),
        );
    }
    if dir.listed_count() == 0 {
        return empty::pane(
            Icon::SearchX,
            fl!("folder-no-match"),
            None,
            Some(
                button::secondary(fl!("folder-show-all"))
                    .on_press(Message::ShowAll)
                    .into(),
            ),
        );
    }
    let selected = dir.selected_index();
    // A running job locks the checks, and the row of the file in work; the other files open.
    let locked = props.batch.is_some_and(|b| b.is_running());
    let busy = props.busy;
    let failures: HashMap<FileId, &str> = props
        .batch
        .map(|b| {
            b.failed()
                .into_iter()
                .filter_map(|(id, reason)| reason.map(|r| (id, r)))
                .collect()
        })
        .unwrap_or_default();
    let rows = dir.files_in_order().enumerate().map(|(index, file)| {
        file_row::view(
            props,
            file,
            RowState {
                index,
                selected: selected == Some(index),
                locked,
                busy: busy == Some(file.id()),
                failure: failures.get(&file.id()).copied(),
            },
        )
    });
    scroll::vertical_with_id(FOLDER_LIST_SCROLLABLE_ID, Column::with_children(rows))
        .on_scroll(|viewport| Message::Scrolled {
            scroll_y: viewport.absolute_offset().y,
            viewport_height: viewport.bounds().height,
        })
        .into()
}

/// A folder is being opened.
fn opening<'a>(spinner_frame: usize) -> Element<'a, Message> {
    container(
        column![
            spinner(spinner_frame, ICON_L, TEXT_SECONDARY),
            text::secondary(fl!("folder-opening"))
        ]
        .spacing(SPACE_S)
        .align_x(Alignment::Center),
    )
    .center(Length::Fill)
    .into()
}

fn search(dir: &Directory, menu_open: bool) -> Element<'_, Message> {
    search_bar::view(
        SearchBar {
            input_id: FILE_SEARCH_BAR_INPUT_ID,
            placeholder: fl!("folder-search-placeholder"),
            value: dir.name_filter(),
            clear_tip: fl!("folder-search-clear"),
            on_clear: Message::SetNameFilter(String::new()),
            on_submit: Message::SetNameFilter(dir.name_filter().to_string()),
            trailing: Some(filter::button(dir, menu_open)),
        },
        Message::SetNameFilter,
    )
}

/// While a search has words and some comments are still loading, those files match by name only:
/// say so, and how many are left. The list updates by itself as they load.
fn searching_comments(dir: &Directory) -> Option<Element<'_, Message>> {
    let left = dir.loading_comment_count();
    (dir.is_searching() && left > 0).then(|| {
        container(text::secondary(fl!(
            "folder-search-comments-loading",
            n = (left as i64)
        )))
        .padding(STRIP_PADDING)
        .width(Length::Fill)
        .into()
    })
}

/// The line over the list while a job runs: why the checks take no clicks (§13.2 "Locks").
fn lock_line<'a>(batch: &BatchState) -> Element<'a, Message> {
    let action = batch.job_action().unwrap_or(batch.action()).label();
    container(
        row![
            icon(Icon::Lock, ICON_MARK, TEXT_SECONDARY),
            text::secondary(fl!("folder-locked", action = action))
        ]
        .spacing(SPACE_S)
        .align_y(Alignment::Center),
    )
    // A text that wraps (a long action name, another language, a narrow list) makes the line
    // taller instead of drawing over the search (#382).
    .padding(Padding {
        top: LOCK_LINE_PADDING_Y,
        bottom: LOCK_LINE_PADDING_Y,
        ..STRIP_PADDING
    })
    .width(Length::Fill)
    .style(style::raised)
    .into()
}

/// How many checked files the search or a filter hides: they are in the job too.
fn hidden_checked(checked: usize, listed_checked: usize) -> usize {
    checked.saturating_sub(listed_checked)
}

/// Batch mode header (§13.6.2): check or uncheck every listed file, invert, and how many are
/// checked, hidden ones too.
fn batch_header<'a>(
    dir: &'a Directory,
    batch: &'a BatchState,
    locked: bool,
    width: f32,
) -> Element<'a, Message> {
    let listed = dir.listed_count();
    let listed_checked = dir
        .files_in_order()
        .filter(|f| batch.is_checked(f.id()))
        .count();
    let all_checked = listed > 0 && listed_checked == listed;
    let all = form::checkbox(fl!("folder-all"), all_checked);
    let all = if locked {
        all
    } else {
        all.on_toggle(|_| Message::ToggleAllChecked)
    };
    let invert = button::ghost(fl!("folder-invert"))
        .on_press_maybe((!locked).then_some(Message::InvertChecks));
    let count = batch.checked_count() as i64;
    let hidden = hidden_checked(batch.checked_count(), listed_checked) as i64;
    let label = if hidden == 0 {
        fl!("folder-checked", count = count)
    } else {
        fl!("folder-checked-hidden", count = count, hidden = hidden)
    };
    // The count goes on a line of its own, under All and Invert, when the one line does not
    // fit the list: a narrow list or a long language makes the header taller instead of drawing
    // over the rows and the next panel (#468, as the lock line, #382).
    let one_line = header_fits(width, &fl!("folder-all"), &fl!("folder-invert"), &label);
    // A count too long even for its own line wraps there, right-aligned too.
    let count_text = text::secondary(label).align_x(Alignment::End);
    let tipped: Element<'a, Message> = if hidden == 0 {
        count_text.into()
    } else {
        tooltip::tip_text(
            count_text,
            fl!("folder-checked-hidden-tip", hidden = hidden),
            // The header is under the rows: the tip opens over them, not over the toolbar.
            Position::Top,
        )
    };
    // Flush right in the room left; the tip opens over the words only.
    let checked = container(tipped)
        .width(Length::Fill)
        .align_x(Alignment::End);
    let controls = row![
        // The All box sits where the rows' boxes sit.
        container(all)
            .padding(Padding {
                left: CHECK_INSET,
                ..Padding::ZERO
            })
            .center_y(ROW_HEIGHT),
        invert,
    ]
    .spacing(SPACE_S)
    .align_y(Alignment::Center);
    let content: Element<'a, Message> = if one_line {
        row![controls, checked]
            .spacing(SPACE_S)
            .align_y(Alignment::Center)
            .into()
    } else {
        column![controls, checked]
            .padding(Padding {
                bottom: SPACE_XS,
                ..Padding::ZERO
            })
            .into()
    };
    let header = container(content)
        .padding(STRIP_PADDING)
        .width(Length::Fill);
    // Its height whenever it changes (on the next event after layout): one line or two, it
    // takes that room from the rows (#694).
    stack![
        header,
        BoundsReporter::new(|bounds| Message::BatchHeaderHeight(bounds.height)).passive()
    ]
    .into()
}

/// Whether the batch header's one line (the All box, Invert and the count `label`) fits a list
/// `width` wide, measured in the font it is drawn in.
fn header_fits(width: f32, all: &str, invert: &str, label: &str) -> bool {
    // The box, then the checkbox's gap to its label (`form::checkbox`).
    let all = CHECK_INSET + CHECK_SIZE + SPACE_S + text::text_width(all, TEXT_BODY);
    // A ghost button's side padding (`ui::button`).
    let invert = 2.0 * SPACE_M + text::text_width(invert, TEXT_BODY);
    let count = text::text_width(label, TEXT_BODY);
    let gaps = 2.0 * SPACE_S + STRIP_PADDING.left + STRIP_PADDING.right;
    all + invert + count + gaps <= width
}

#[cfg(test)]
mod tests {
    use super::{header_fits, hidden_checked};

    /// #468: the count leaves the line of All and Invert only when they do not fit together.
    #[test]
    fn the_count_has_its_own_line_only_in_a_narrow_list() {
        assert!(header_fits(400.0, "All", "Invert", "2 checked"));
        assert!(!header_fits(
            200.0,
            "Все",
            "Обратить",
            "Отмечено: 2 · скрыто: 1"
        ));
        assert!(!header_fits(150.0, "All", "Invert", "2 checked"));
    }

    #[test]
    fn checked_files_outside_the_list_count_as_hidden() {
        assert_eq!(hidden_checked(12, 9), 3);
        assert_eq!(hidden_checked(4, 4), 0);
        assert_eq!(hidden_checked(0, 0), 0);
    }
}
