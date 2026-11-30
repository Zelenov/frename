//! Batch mode's header sits under the rows and takes room from the list (#682). The rows keep
//! their place; only an open file that showed whole and is now under the header is scrolled
//! back into view: when the header comes, and when it grows (its count wraps onto a second
//! line). The view reports the list's and the header's heights whenever they change (#694).

/// Where to scroll so the open file, whose row spans `row_top..row_top + row_height`, shows
/// again, in a list scrolled to `offset` whose rows' viewport is `viewport` high, after the
/// header grew by `grew` (its whole height when it just came): only when the row showed whole
/// before and is now cut or hidden by the header. `None` leaves the rows where they are.
pub fn target(row_top: f32, row_height: f32, offset: f32, viewport: f32, grew: f32) -> Option<f32> {
    let row_bottom = row_top + row_height;
    let bottom_now = offset + viewport;
    let showed_whole = row_top >= offset && row_bottom <= bottom_now + grew;
    (showed_whole && row_bottom > bottom_now).then_some(row_bottom - viewport)
}

#[cfg(test)]
mod tests {
    use super::target;

    const H: f32 = 52.0;

    /// Ten rows showed at `offset`; the header took `grew` of them.
    fn after(row: f32, offset: f32, grew: f32) -> Option<f32> {
        target(row * H, H, offset, 10.0 * H - grew, grew)
    }

    #[test]
    fn the_last_whole_row_scrolls_just_enough_to_show_it() {
        // Row 9 (the tenth) ended at the old bottom; a 32 px header covers its lower part.
        assert_eq!(after(9.0, 0.0, 32.0), Some(32.0));
        // A two-line header taller than a row hides row 9 whole: it still comes back.
        assert_eq!(after(9.0, 0.0, 60.0), Some(60.0));
        // Scrolled down by three rows: the same, from there.
        assert_eq!(after(12.0, 3.0 * H, 32.0), Some(3.0 * H + 32.0));
    }

    #[test]
    fn a_row_the_header_does_not_cover_stays_where_it_is() {
        assert_eq!(after(4.0, 0.0, 32.0), None);
        assert_eq!(after(8.0, 0.0, 32.0), None);
    }

    #[test]
    fn a_row_out_of_view_before_stays_out_of_view() {
        // Above the view.
        assert_eq!(after(1.0, 5.0 * H, 32.0), None);
        // Below the old bottom, only partly shown before.
        assert_eq!(after(9.5, 0.0, 32.0), None);
        // Far below.
        assert_eq!(after(15.0, 0.0, 32.0), None);
        // Cut by a header that did not grow: the editor scrolled it there.
        assert_eq!(target(9.0 * H, H, 0.0, 10.0 * H - 32.0, 0.0), None);
    }
}
