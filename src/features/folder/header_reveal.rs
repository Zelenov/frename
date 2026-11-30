//! Batch mode's header sits under the rows and takes room from the list (#682). The rows keep
//! their place; only an open file that showed whole and is now under the header is scrolled
//! back into view. The header's height is only known after layout (it can wrap to two lines),
//! so the workspace measures the list with [`measure`] once batch mode is on or the header may
//! have grown, then asks [`target`]. A scroll to the open file measures first too, so it never
//! goes by a viewport height from before the header came, went or grew (#694).

use iced::advanced::widget::operation::{Outcome, Scrollable};
use iced::advanced::widget::{Id, Operation};
use iced::{Rectangle, Task, Vector};

use super::{FOLDER_BATCH_HEADER_ID, FOLDER_LIST_SCROLLABLE_ID};

/// The file list as laid out, with the batch header under it or not.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Layout {
    /// The list's scroll offset.
    pub offset: f32,
    /// The height of the rows' viewport, the header's room taken.
    pub viewport: f32,
    /// The header's height (0 without it). For [`target`]: the room the header took from the
    /// viewport since the open file last showed whole.
    pub header: f32,
}

/// Measure the list and the batch header as they are laid out now; `None` when no list of rows
/// is shown (no folder, a folder still opening, an empty or fully filtered folder).
pub fn measure() -> Task<Option<Layout>> {
    #[derive(Default)]
    struct Measure {
        list: Option<(f32, f32)>,
        header: Option<f32>,
    }

    impl Operation<Option<Layout>> for Measure {
        fn traverse(&mut self, operate: &mut dyn FnMut(&mut dyn Operation<Option<Layout>>)) {
            operate(self);
        }

        fn container(&mut self, id: Option<&Id>, bounds: Rectangle) {
            if id == Some(&Id::new(FOLDER_BATCH_HEADER_ID)) {
                self.header = Some(bounds.height);
            }
        }

        fn scrollable(
            &mut self,
            id: Option<&Id>,
            bounds: Rectangle,
            _content_bounds: Rectangle,
            translation: Vector,
            _state: &mut dyn Scrollable,
        ) {
            if id == Some(&Id::new(FOLDER_LIST_SCROLLABLE_ID)) {
                self.list = Some((translation.y, bounds.height));
            }
        }

        fn finish(&self) -> Outcome<Option<Layout>> {
            Outcome::Some(self.list.map(|(offset, viewport)| Layout {
                offset,
                viewport,
                header: self.header.unwrap_or(0.0),
            }))
        }
    }

    iced::advanced::widget::operate(Measure::default())
}

/// Where to scroll so the open file, whose row spans `row_top..row_top + row_height`, shows
/// again: only when it showed whole before the header took its room and is now cut or hidden
/// by it. `None` leaves the rows where they are.
pub fn target(row_top: f32, row_height: f32, layout: Layout) -> Option<f32> {
    let row_bottom = row_top + row_height;
    let bottom_now = layout.offset + layout.viewport;
    let showed_whole = row_top >= layout.offset && row_bottom <= bottom_now + layout.header;
    (showed_whole && row_bottom > bottom_now).then_some(row_bottom - layout.viewport)
}

#[cfg(test)]
mod tests {
    use super::{target, Layout};

    const H: f32 = 52.0;

    fn layout(offset: f32, header: f32) -> Layout {
        // Ten rows showed; the header takes `header` of them.
        Layout {
            offset,
            viewport: 10.0 * H - header,
            header,
        }
    }

    #[test]
    fn the_last_whole_row_scrolls_just_enough_to_show_it() {
        // Row 9 (the tenth) ended at the old bottom; a 32 px header covers its lower part.
        assert_eq!(target(9.0 * H, H, layout(0.0, 32.0)), Some(32.0));
        // A two-line header taller than a row hides row 9 whole: it still comes back.
        assert_eq!(target(9.0 * H, H, layout(0.0, 60.0)), Some(60.0));
        // Scrolled down by three rows: the same, from there.
        assert_eq!(
            target(12.0 * H, H, layout(3.0 * H, 32.0)),
            Some(3.0 * H + 32.0)
        );
    }

    #[test]
    fn a_row_the_header_does_not_cover_stays_where_it_is() {
        assert_eq!(target(4.0 * H, H, layout(0.0, 32.0)), None);
        assert_eq!(target(8.0 * H, H, layout(0.0, 32.0)), None);
    }

    #[test]
    fn a_row_out_of_view_before_stays_out_of_view() {
        // Above the view.
        assert_eq!(target(1.0 * H, H, layout(5.0 * H, 32.0)), None);
        // Below the old bottom, only partly shown before.
        assert_eq!(target(9.5 * H, H, layout(0.0, 32.0)), None);
        // Far below.
        assert_eq!(target(15.0 * H, H, layout(0.0, 32.0)), None);
    }
}
