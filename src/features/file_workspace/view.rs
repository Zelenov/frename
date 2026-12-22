//! UI for the tags area (design system §13.5): from top to bottom the tag search, the starred
//! strip, the tag grid, the order strip, the file name card, the height handle and the comment.
//!
//! Only this module knows the layout of the tags area. The file list keeps using
//! [crate::widgets::file_name_display].

use iced::keyboard::key::Named;
use iced::widget::{
    column, container, responsive, row, space, stack, text_editor as text_editor_widget, Id,
};
use iced::{Alignment, Element, Length, Padding};

use crate::ui::icon_button::IconButton;
use crate::ui::icons::{icon, Icon};
use crate::ui::palette::TagPalette;
use crate::ui::tokens::*;
use crate::ui::tooltip::Position;
use crate::ui::{scroll, style, text, tooltip};
use crate::widgets::height_handle::HeightHandle;
use crate::widgets::search_bar::{self, SearchBar};
use crate::widgets::starred_tags_panel;

use crate::features::{file_name_panel, sync_panel, tag_grid, tag_panel};

use super::{ClipAction, ClipActions, CommentLayout, FileWorkspace, Message};

/// The scrollable around the comment box, snapped to its end while typing on the last line.
pub const COMMENT_SCROLLABLE_ID: &str = "comment-scrollable";
/// The comment box itself, so a shortcut can tell whether the user is writing in it.
pub const COMMENT_EDITOR_ID: &str = "comment-editor";

/// The area's inset below the search bar: 8 at the sides and the bottom, none on top, so the
/// grid lines up with the search field and the other columns.
const AREA_PADDING: Padding = Padding {
    top: 0.0,
    right: SPACE_S,
    bottom: SPACE_S,
    left: SPACE_S,
};

/// The comment's text keeps clear of the buttons over its top right corner
/// (`COMMENT_CORNER_WIDTH`).
const COMMENT_PADDING: Padding = Padding {
    top: CONTROL_PADDING_Y,
    right: COMMENT_CORNER_WIDTH,
    bottom: CONTROL_PADDING_Y,
    left: SPACE_S,
};

/// The comment's padding. When the corner is a row of its own, the text starts below it and
/// takes the whole width; otherwise it keeps clear of the corner to its right.
fn comment_padding(own_row: bool) -> Padding {
    if own_row {
        Padding {
            top: COMMENT_PADDING.top + COMMENT_CORNER_ROW,
            right: SPACE_S,
            ..COMMENT_PADDING
        }
    } else {
        COMMENT_PADDING
    }
}

/// The height of the corner as a row of its own: its buttons and the inset above them.
const COMMENT_CORNER_ROW: f32 = SPACE_XXS + ICON_BUTTON_SMALL;

/// The expand button's place in the comment's corner, clear of the scroll gutter.
const TOGGLE_PADDING: Padding = Padding {
    top: SPACE_XXS,
    right: SCROLL_GUTTER + SPACE_XXS,
    bottom: 0.0,
    left: 0.0,
};

/// What the tags area says about the open clip besides its tags.
pub struct Status<'a> {
    /// Whether the clip's edits are in its file.
    pub save_status: Option<file_name_panel::SaveStatus>,
    /// The paid actions of the clip, for the buttons of the comment's corner.
    pub clip_actions: ClipActions,
    /// How the In and Out chips write their times (Settings → Time display).
    pub time_format: frename_core::TimeFormat,
    /// The folder's notes for the AI (#310); empty when it has none. A mark next to the AI
    /// buttons says they are on.
    pub ai_notes: &'a str,
}

/// Render the tags area.
pub fn view<'a, S>(
    file_workspace: &'a FileWorkspace<S>,
    tag_panel_state: &'a tag_panel::TagPanelState,
    file_name_panel_state: &'a file_name_panel::FileNamePanelState,
    is_synced: bool,
    sync_locked: bool,
    tag_palette: TagPalette,
    status: Status,
) -> Element<'a, Message>
where
    S: frename_core::StoredTagStore + Clone,
{
    let tag_list = file_workspace.tag_list();
    let search = tag_search(file_workspace, tag_list);
    let grid = tag_grid::view::view(
        tag_panel_state,
        file_workspace.file(),
        tag_list,
        tag_palette,
    )
    .map(Message::TagPanel);
    let grid = container(grid).height(Length::Fill).width(Length::Fill);

    // No clip open: the grid's empty state alone; nothing to order, name or comment on.
    if file_workspace.file().is_none() {
        return column![search, container(grid).padding(AREA_PADDING)].into();
    }

    let comment_box = comment(file_workspace, status.clip_actions, status.ai_notes);
    // Expanded, the comment box is the whole area.
    if file_workspace.comment_expanded() {
        return container(comment_box)
            .width(Length::Fill)
            .height(Length::Fill)
            .padding(AREA_PADDING)
            .into();
    }

    let columns = tag_grid::view::grid_columns(tag_panel_state, tag_list);
    let starred = starred_tags_panel::view(
        tag_list,
        columns,
        tag_panel_state.selected_tag_id(),
        tag_palette,
    )
    .map(|strip| strip.map(Message::TagPanel));
    // Nothing to order while the folder has no tags.
    let order = tag_list
        .has_tags()
        .then(|| sync_panel::view::view(is_synced, sync_locked).map(Message::SyncPanel));
    let card = file_name_panel::view::view(
        file_name_panel_state,
        tag_list,
        tag_palette,
        status.save_status,
        status.time_format,
    )
    .map(Message::FileNamePanel);
    // Dragging the handle up makes the comment box taller.
    let handle = HeightHandle::new(|grow| Message::CommentLayout(CommentLayout::Grow(grow)));

    let content = area(
        starred,
        grid.into(),
        order,
        card,
        handle.into(),
        comment_box,
    );

    column![
        search,
        container(content)
            .width(Length::Fill)
            .height(Length::Fill)
            .padding(AREA_PADDING),
    ]
    .into()
}

/// The starred strip, the grid, the order strip, the card, the handle and the comment, 4 px
/// apart. The strip and the order strip come and go; the comment box must not move with them in
/// the column's children, or its text editor starts over and loses the keyboard focus. So the
/// three that stay and go share one child, which is always there. The grid keeps its place in
/// that child too, or it starts over and scrolls back to its top (#314): the starred strip is
/// always there, empty when nothing is starred, and brings its own gap below.
fn area<'a>(
    starred: Option<Element<'a, Message>>,
    grid: Element<'a, Message>,
    order: Option<Element<'a, Message>>,
    card: Element<'a, Message>,
    handle: Element<'a, Message>,
    comment_box: Element<'a, Message>,
) -> iced::widget::Column<'a, Message> {
    let starred: Element<'a, Message> = match starred {
        Some(strip) => container(strip)
            .padding(Padding {
                bottom: SPACE_XS,
                ..Padding::ZERO
            })
            .into(),
        None => space().into(),
    };
    let grid_and_order = column![grid]
        .push(order)
        .spacing(SPACE_XS)
        .width(Length::Fill)
        .height(Length::Fill);
    let tags = column![starred, grid_and_order]
        .width(Length::Fill)
        .height(Length::Fill);
    column![tags, card, handle, comment_box]
        .spacing(SPACE_XS)
        .width(Length::Fill)
        .height(Length::Fill)
}

/// The tag search: typing anywhere in the window types here; Enter creates the tag when the
/// text names none, otherwise it only keeps the text.
fn tag_search<'a, S>(
    file_workspace: &'a FileWorkspace<S>,
    tag_list: &'a frename_core::TagList<S>,
) -> Element<'a, Message>
where
    S: frename_core::StoredTagStore + Clone,
{
    let filter = tag_list.filter_query();
    let on_submit = if !filter.trim().is_empty()
        && !file_workspace.has_tag_with_name(filter.trim())
        && frename_core::is_allowed_tag_name(filter.trim())
    {
        Message::TagPanel(tag_panel::Message::CreateTag(filter.trim().to_string()))
    } else {
        Message::TagPanel(tag_panel::Message::SetFilter(filter.to_string()))
    };
    search_bar::view(
        SearchBar {
            input_id: search_bar::SEARCH_BAR_INPUT_ID,
            placeholder: fl!("file-workspace-search-placeholder"),
            value: filter,
            clear_tip: fl!("file-workspace-search-clear"),
            on_clear: Message::TagPanel(tag_panel::Message::SetFilter(String::new())),
            on_submit,
            trailing: None,
        },
        |s| Message::TagPanel(tag_panel::Message::SetFilter(s)),
    )
}

/// The comment (§13.5.7): a multi-line field with the expand button in its top right corner.
fn comment<'a, S>(
    file_workspace: &'a FileWorkspace<S>,
    clip_actions: ClipActions,
    ai_notes: &str,
) -> Element<'a, Message>
where
    S: frename_core::StoredTagStore + Clone,
{
    let expanded = file_workspace.comment_expanded();
    // The notes mark makes the corner wider than the text's right margin, by a width that
    // depends on the language: the corner then gets its own row above the text (#370), as it
    // does in the expanded box, which has the height to spare.
    let has_notes = !ai_notes.trim().is_empty();
    let own_row = has_notes || expanded;
    let padding = comment_padding(own_row);
    // The editor grows with its text inside a scrollable, which shows the scroll bar the
    // editor itself does not draw (unbounded, it also leaves the wheel to the scrollable). It
    // is at least as tall as the box, expanded or not, so a click anywhere in it lands in the
    // editor.
    let comment_scroll = responsive(move |size| {
        let comment_editor = text_editor_widget(&file_workspace.comment_content)
            .id(Id::new(COMMENT_EDITOR_ID))
            .on_action(Message::CommentAction)
            .placeholder(fl!("file-workspace-comment-placeholder"))
            .height(Length::Shrink)
            // iced adds the padding after the minimum: without taking it off, the editor is a
            // little taller than the box, scrolls, and its top edge goes out of sight.
            .min_height((size.height - padding.y()).max(0.0))
            .size(TEXT_BODY)
            .padding(padding)
            .style(style::bare_text_editor)
            // Explicitly capture Enter so the event is not treated as Ignored by Iced,
            // which prevents Windows from playing the system beep for unhandled WM_CHAR(0x0D).
            // Only while the box has the keys: otherwise Enter would type a newline into the
            // comment from anywhere, and never reach the window's Enter (the recent folders
            // list takes it while it is open).
            .key_binding(comment_key_binding);
        scroll::vertical_with_id(COMMENT_SCROLLABLE_ID, comment_editor).into()
    });
    // The corner lies over the editor, so a click anywhere in the box still lands in it. As a
    // row of its own it is the field's colour across the width (short of the scroll gutter), so
    // text scrolled up goes under it out of sight; the text starts below it.
    let buttons = container(corner(clip_actions, expanded, has_notes, ai_notes))
        .align_right(Length::Fill)
        .padding(Padding {
            right: SPACE_XXS,
            ..TOGGLE_PADDING
        });
    let buttons = if own_row {
        buttons.style(style::field_fill)
    } else {
        buttons
    };
    let corner = container(buttons).padding(Padding {
        right: SCROLL_GUTTER,
        ..Padding::ZERO
    });
    // The box draws the field's fill and edge (and the focus ring) outside the scroll area, so
    // the edge stays put while the text scrolls, and the scrollbar sits inside the box. It keeps
    // the ring's width free inside, so the ring never covers the text.
    container(stack![comment_scroll, corner])
        .padding(RING)
        .style(style::field_box(file_workspace.comment_focused()))
        .width(Length::Fill)
        .height(if expanded {
            Length::Fill
        } else {
            Length::Fixed(file_workspace.comment_height())
        })
        .into()
}

/// The buttons in the comment's top right corner (#370: `COMMENT_CORNER_BUTTONS` of them), and
/// the notes mark before them while the folder has notes for the AI.
fn corner<'a>(
    clip_actions: ClipActions,
    expanded: bool,
    has_notes: bool,
    ai_notes: &str,
) -> iced::widget::Row<'a, Message> {
    let (glyph, tip) = if expanded {
        (Icon::Minimize, fl!("file-workspace-comment-collapse"))
    } else {
        (Icon::Maximize, fl!("file-workspace-comment-expand"))
    };
    let toggle = IconButton::new(glyph)
        .small()
        .tip(tip, Position::Left)
        .on_press(Message::CommentLayout(CommentLayout::ToggleExpanded));
    // The clip's paid actions beside it: a latched button while one is asked for or running.
    let clip_action = |glyph, state, idle: String, queued: String, running: String, press| {
        let tip = match state {
            ClipAction::Idle => idle,
            ClipAction::Queued => queued,
            ClipAction::Running => running,
        };
        IconButton::new(glyph)
            .small()
            .latched(state != ClipAction::Idle)
            .tip(tip, Position::Left)
            .on_press(press)
    };
    let describe = clip_action(
        Icon::Sparkles,
        clip_actions.describe,
        fl!("file-workspace-describe-clip"),
        fl!("file-workspace-describe-clip-queued"),
        fl!("file-workspace-describe-clip-running"),
        Message::DescribeClip,
    );
    let subtitles = clip_action(
        Icon::Captions,
        clip_actions.subtitles,
        fl!("file-workspace-subtitles-clip"),
        fl!("file-workspace-subtitles-clip-queued"),
        fl!("file-workspace-subtitles-clip-running"),
        Message::SubtitlesClip,
    );
    let suggest_tags = clip_action(
        Icon::Tag,
        clip_actions.suggest_tags,
        fl!("file-workspace-suggest-tags-clip"),
        fl!("file-workspace-suggest-tags-clip-queued"),
        fl!("file-workspace-suggest-tags-clip-running"),
        Message::SuggestTagsClip,
    );
    // The folder's notes go with every AI request: a mark says so, with the notes as its tip.
    let notes_on = has_notes.then(|| {
        tooltip::tip_text(
            row![
                icon(Icon::FileText, ICON_S, ACCENT_TEXT),
                text::caption(fl!("file-workspace-ai-notes-on")).color(ACCENT_TEXT)
            ]
            .spacing(SPACE_XXS)
            .align_y(Alignment::Center),
            fl!("file-workspace-ai-notes-tip", notes = ai_notes.trim()),
            Position::Left,
        )
    });
    row![notes_on, suggest_tags, describe, subtitles, toggle]
        .spacing(SPACE_XXS)
        .align_y(Alignment::Center)
}

/// The comment box's keys: Enter is captured only while the box has the keys (see the comment
/// where it is used), everything else is iced's own.
fn comment_key_binding<M>(
    press: iced::widget::text_editor::KeyPress,
) -> Option<iced::widget::text_editor::Binding<M>> {
    use iced::widget::text_editor::{Binding, Status};
    if matches!(press.key, iced::keyboard::Key::Named(Named::Enter))
        && matches!(press.status, Status::Focused { .. })
    {
        Some(Binding::Enter)
    } else {
        Binding::from_key_press(press)
    }
}

#[cfg(test)]
mod area_tests {
    use super::*;
    use iced::advanced::widget::{tree, Tree};
    use iced::advanced::Widget;
    use iced::widget::{scrollable, space};

    /// The comment box keeps its place whatever shows above it (#303).
    #[test]
    fn the_comment_box_keeps_its_place_when_the_strips_come_and_go() {
        let part = || -> Element<'static, Message> { space().into() };
        let children = |starred: bool, order: bool| {
            let column = area(
                starred.then(part),
                part(),
                order.then(part),
                part(),
                part(),
                part(),
            );
            Widget::<Message, _, _>::children(&column).len()
        };
        assert_eq!(children(true, true), 4);
        assert_eq!(children(false, true), 4);
        assert_eq!(children(true, false), 4);
        assert_eq!(children(false, false), 4);
    }

    /// The grid keeps its place, and so its scroll position, whatever shows around it (#314).
    #[test]
    fn the_grid_keeps_its_place_when_the_strips_come_and_go() {
        let part = || -> Element<'static, Message> { space().into() };
        let grid = || -> Element<'static, Message> { scrollable(space()).into() };
        fn path_to(tree: &Tree, tag: tree::Tag) -> Option<Vec<usize>> {
            if tree.tag == tag {
                return Some(Vec::new());
            }
            tree.children.iter().enumerate().find_map(|(i, child)| {
                let mut path = path_to(child, tag)?;
                path.insert(0, i);
                Some(path)
            })
        }
        let place = |starred: bool, order: bool| {
            let column: Element<'static, Message> = area(
                starred.then(part),
                grid(),
                order.then(part),
                part(),
                part(),
                part(),
            )
            .into();
            path_to(&Tree::new(&column), Tree::new(&grid()).tag).expect("the grid is there")
        };
        let bare = place(false, false);
        assert_eq!(place(true, false), bare);
        assert_eq!(place(false, true), bare);
        assert_eq!(place(true, true), bare);
    }

    /// The text keeps clear of the corner's buttons (#370): the margin counts every button the
    /// corner has, and with notes the box still fits a line under the corner's own row.
    #[test]
    fn the_comment_text_keeps_clear_of_the_corner() {
        let actions = ClipActions {
            describe: ClipAction::Idle,
            subtitles: ClipAction::Idle,
            suggest_tags: ClipAction::Idle,
        };
        let buttons = Widget::<Message, _, _>::children(&corner(actions, false, false, "")).len();
        assert_eq!(buttons, COMMENT_CORNER_BUTTONS);
        // The count is what guards #370 (a button added, the margin not); the corner is inset
        // by the gutter and its padding, the text by the gutter.
        let corner_width = buttons as f32 * ICON_BUTTON_SMALL + (buttons - 1) as f32 * SPACE_XXS;
        assert!(COMMENT_PADDING.right + SCROLL_GUTTER >= TOGGLE_PADDING.right + corner_width);
        assert!(comment_padding(true).right < COMMENT_PADDING.right);
        // The smallest box fits one line under the corner's own row.
        assert!(COMMENT_MIN_HEIGHT >= 2.0 * RING + comment_padding(true).y() + LINE_BODY);
    }
}

#[cfg(test)]
mod key_tests {
    use super::*;
    use iced::widget::text_editor::{Binding, KeyPress, Status};

    fn enter(status: Status) -> KeyPress {
        let key = iced::keyboard::Key::Named(Named::Enter);
        KeyPress {
            key: key.clone(),
            modified_key: key,
            physical_key: iced::keyboard::key::Physical::Code(iced::keyboard::key::Code::Enter),
            modifiers: iced::keyboard::Modifiers::empty(),
            text: None,
            status,
        }
    }

    #[test]
    fn enter_is_the_boxs_only_while_it_has_the_keys() {
        let focused = Status::Focused { is_hovered: false };
        assert!(matches!(
            comment_key_binding::<()>(enter(focused)),
            Some(Binding::Enter)
        ));
        assert!(comment_key_binding::<()>(enter(Status::Active)).is_none());
        assert!(comment_key_binding::<()>(enter(Status::Hovered)).is_none());
    }
}
