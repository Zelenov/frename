//! Tag management for file classification.
//! TagList is generic over the store type S (like Directory). Store is used to load stored tags and to add tags.
//!
//! Storage: [tags_by_id] (hash) for all tag data; [tags_ordered] (order + tag id only). Display = ordered; filtered = display filtered by name.
//!
//! Initialization order:
//! 1. Stored [all] → hash (checked = exists in snapshot, order = from db, starred = from db).
//! 2. Snapshot [where value not in stored] → hash (checked = true, order = 0).
//! 3. ALL stored → display in DB order.
//! 4. Dedupe snapshot (first occurrence wins), then reverse.
//! 5. Snapshot-only (unsaved) tags → insert in display after their nearest snapshot predecessor that is
//!    already in display. Tags with no in-display predecessor go to the front.
//! 6. selected_tag_ids = display_tag_ids.clone().
//! 7. sync_order_from(snapshot): reorder snapshot items in selected to exactly match snapshot sequence.
//!    Non-snapshot items keep their relative positions.
//! 8. Compute is_selected_match_display_order (= checked tags in same relative order in both).
//!    sync_locked starts true; clamped to sync_locked AND is_selected_match_display_order.

use std::collections::{HashMap, HashSet};

use uuid::Uuid;

use super::{
    tag::{Tag, TagId},
    FileSnapshot, StoredTag, Unread,
};
use crate::markers::{sort_markers, Marker};
use crate::ordered::{OrderKey, OrderedCollection};
use crate::{db::StoredTagStore, OrderedThing};

/// Number of tag colors in the UI palette (must match the UI crate).
const TAG_PALETTE_LEN: u8 = 16;

/// The order of the tags (the grid's and the file name's) and the lock, as Sync up, Sync down
/// and the lock change them; kept to undo and redo those. Tags are kept by name: the ids of
/// tags not in the database change whenever the list is rebuilt (an undo, a refresh).
#[derive(Clone)]
pub struct TagOrderState {
    display: Vec<String>,
    selected: Vec<String>,
    sync_locked: bool,
}

impl TagOrderState {
    /// Whether `other` has the same orders and lock.
    pub fn same_as(&self, other: &TagOrderState) -> bool {
        self.sync_locked == other.sync_locked
            && self.display == other.display
            && self.selected == other.selected
    }
}

/// A collection of available tags. Generic over the store type S (load and add stored tags).
#[derive(Clone, Debug)]
pub struct TagList<S> {
    store: S,
    /// All tags by id (the only storage for tag data).
    tags_by_id: HashMap<TagId, Tag>,
    /// Tag ids in display order (tag panel with checkboxes). Order set once at init; never changed. Saving uses order from this.
    display_tag_ids: OrderedCollection<TagId, ()>,
    /// Tag ids that pass the filter (search bar). UI-only for tag panel.
    filtered_display_tag_ids: Vec<TagId>,
    /// All tag ids in order for this file; order changed only via file name panel drag. Duplicates [display_tag_ids] set; file name panel shows only the checked (selected) ones in this order.
    selected_tag_ids: OrderedCollection<TagId, ()>,
    /// Case-insensitive filter: only tags whose text contains this string are shown.
    filter_query: String,
    /// A save of the order in `display_tag_ids` was refused, so it may not be the one on disk. The
    /// next save of the order that takes clears it.
    display_order_unsaved: bool,
    /// Counter for assigning sequential tag colors (cycles through palette). Avoids timer-resolution bias.
    color_counter: u8,
    /// Name without extension (from snapshot at construction).
    name_without_extension: String,
    /// File extension (from snapshot at construction).
    extension: String,
    /// Initial file name (from snapshot at construction).
    initial_file_name: String,
    /// Segment start in seconds, if set.
    segment_start: Option<f32>,
    /// Segment end in seconds, if set.
    segment_end: Option<f32>,
    /// What the video holds that could not be read ([`FileSnapshot::unread`]).
    unread: Unread,
    /// Comment text for this file (from snapshot at construction).
    comment: String,
    /// Clip markers of the open file, in time order; `None` when not read or the file cannot
    /// hold them (see [`FileSnapshot::markers`]).
    markers: Option<Vec<Marker>>,
    /// Whether the checked-tag order in selected matches the order in display (cached, updated on every mutation).
    is_selected_match_display_order: bool,
    /// When true, reordering chips in the file name panel immediately syncs the new order to display/DB.
    /// Toggled by the lock button (only when is_selected_match_display_order is true).
    /// Automatically set to false when the two orders diverge.
    sync_locked: bool,
}

/// Returns the match rank for a non-empty, pre-lowercased query against a tag name.
/// None    = no match (tag hidden)
/// Some(0) = full match
/// Some(1) = prefix match
/// Some(2) = contains match
fn match_rank(query_lower: &str, tag_name: &str) -> Option<u8> {
    let name_lower = tag_name.to_lowercase();
    if name_lower == query_lower {
        return Some(0);
    }
    if name_lower.starts_with(query_lower) {
        return Some(1);
    }
    if name_lower.contains(query_lower) {
        return Some(2);
    }
    None
}

/// Like `match_rank`, but also tries the QWERTY-transliterated version of the query
/// so that Russian-layout input matches English tag names.
fn match_rank_translit(query_lower: &str, tag_name: &str) -> Option<u8> {
    let direct = match_rank(query_lower, tag_name);
    let qwerty = crate::transliteration::ru_to_qwerty(query_lower);
    if qwerty == query_lower {
        return direct;
    }
    let via_qwerty = match_rank(&qwerty, tag_name);
    match (direct, via_qwerty) {
        (Some(a), Some(b)) => Some(a.min(b)),
        (a, b) => a.or(b),
    }
}

impl<S> TagList<S> {
    /// Returns the next color index from the sequential counter (cycles through 0..TAG_PALETTE_LEN).
    fn next_color_index(&mut self) -> u8 {
        let index = self.color_counter % TAG_PALETTE_LEN;
        self.color_counter = self.color_counter.wrapping_add(1);
        index
    }

    fn tag_matches_filter(&self, t: &Tag) -> bool {
        let q = self.filter_query.trim().to_lowercase();
        q.is_empty() || match_rank_translit(&q, t.tag()).is_some()
    }

    fn rebuild_filtered_display_tag_ids(&mut self) {
        // Filter (preserving display order), then stable-sort by (section, rank):
        //   section: 0 = unstored, 1 = stored
        //   rank:    0 = full match, 1 = prefix match, 2 = contains match
        // sort_by_key is stable so ties keep the original display order.
        let mut filtered: Vec<TagId> = self
            .display_tag_ids
            .iter()
            .map(|(id, _, _)| *id)
            .filter_map(|id| self.tags_by_id.get(&id))
            .filter(|t| self.tag_matches_filter(t))
            .map(|t| t.id())
            .collect();
        let q = self.filter_query.trim().to_lowercase();
        filtered.sort_by_key(|id| {
            let tag = self.tags_by_id.get(id);
            let section: u8 = if tag.is_none_or(|t| !t.is_stored()) {
                0
            } else {
                1
            };
            let rank: u8 = if q.is_empty() {
                0
            } else {
                tag.and_then(|t| match_rank_translit(&q, t.tag()))
                    .unwrap_or(2)
            };
            (section, rank)
        });
        self.filtered_display_tag_ids = filtered;
    }

    /// Checked (selected) tag ids in [selected_tag_ids] order (file name panel order).
    fn checked_ids_in_selected_order(&self) -> Vec<TagId> {
        self.selected_tag_ids
            .iter()
            .map(|(id, _, _)| *id)
            .filter(|id| self.tags_by_id.get(id).is_some_and(|t| t.is_checked()))
            .collect()
    }
}

impl<S: StoredTagStore + Clone> TagList<S> {
    /// Create a new TagList from the store and the initial file snapshot
    pub fn new(store: S, file_snapshot: FileSnapshot) -> Self {
        let name_without_extension = file_snapshot.name_without_extension().to_string();
        let extension = file_snapshot.extension().to_string();
        let initial_file_name = file_snapshot.initial_file_name().to_string();
        let unread = file_snapshot.unread();
        let segment_start = file_snapshot.segment_start();
        let segment_end = file_snapshot.segment_end();
        let comment = file_snapshot.comment().to_string();
        let markers = file_snapshot.markers().map(|markers| {
            let mut markers = markers.to_vec();
            sort_markers(&mut markers);
            markers
        });
        let stored_tags = store.get_stored_tags().unwrap_or_default();
        let color_mapping = store.get_tag_color_mapping().unwrap_or_default();
        let snapshot_tags = file_snapshot.tags();

        // 1. Stored [all] → hash (checked = exists in snapshot, order = from db, starred = from db)
        let mut tags_by_id = HashMap::new();
        let mut value_to_id: HashMap<String, TagId> = HashMap::new();
        for st in stored_tags.iter() {
            let id = TagId(st.id());
            let color_index = color_mapping.color_index_for(st.value());
            let order = st.sort_order();
            let checked = file_snapshot.has_tag(st.value());
            let mut tag =
                Tag::with_id_order_checked(id, st.value(), color_index, true, order, checked);
            tag.set_starred(st.starred());
            tags_by_id.insert(id, tag);
            value_to_id.insert(st.value().to_string(), id);
        }

        // 2. Snapshot [where value has no tag yet] → hash (checked = true, order = 0). A name the
        //    clip repeats (rough.rough.clip.mp4) gets one tag, not an orphan copy (#637).
        for name in snapshot_tags.iter() {
            if value_to_id.contains_key(name.as_str()) {
                continue;
            }
            let id = TagId::new();
            let tag = Tag::with_id_order_checked(id, name.as_str(), 0, false, 0, true);
            tags_by_id.insert(id, tag);
            value_to_id.insert(name.clone(), id);
        }

        // 3. ALL stored → display in DB order.
        let mut display_tag_ids: OrderedCollection<TagId, ()> = OrderedCollection::new();
        for st in stored_tags.iter() {
            let id = TagId(st.id());
            let order = st.sort_order();
            display_tag_ids.insert(id, (), order);
        }

        // 4. Dedupe snapshot (first occurrence wins) and reverse for step 5 and 7 iteration.
        let snapshot_deduped_reversed: Vec<String> = {
            let mut seen = HashSet::new();
            let mut v: Vec<String> = snapshot_tags
                .iter()
                .filter(|s| seen.insert((*s).clone()))
                .cloned()
                .collect();
            v.reverse();
            v
        };

        // 5. Snapshot-only (unsaved) tags → insert in display after their nearest snapshot
        //    predecessor that is already in display. Tags with no in-display predecessor go first.
        //    Stored snapshot tags are already at their DB positions from step 3.
        let snapshot_forward_ids: Vec<TagId> = snapshot_deduped_reversed
            .iter()
            .rev()
            .filter_map(|n| value_to_id.get(n.as_str()))
            .copied()
            .collect();
        for (idx, &id) in snapshot_forward_ids.iter().enumerate() {
            if display_tag_ids.get(&id).is_some() {
                continue;
            } // stored → already in display
              // Nearest in-display predecessor (scan backwards through snapshot up to this tag).
            let after_id = snapshot_forward_ids[..idx]
                .iter()
                .rev()
                .find(|&&pred| display_tag_ids.get(&pred).is_some())
                .copied();
            display_tag_ids.insert_after(id, (), after_id.as_ref());
        }

        // 6. selected_tag_ids starts as a copy of display order.
        let mut selected_tag_ids = display_tag_ids.clone();

        // 7. Sync checked-tag order in selected_tag_ids to exactly match snapshot order.
        //    Non-snapshot tags keep their relative positions among themselves.
        {
            let mut snapshot_ordered: OrderedCollection<TagId, ()> = OrderedCollection::new();
            let mut last: Option<TagId> = None;
            for name in snapshot_deduped_reversed.iter().rev() {
                if let Some(&id) = value_to_id.get(name.as_str()) {
                    snapshot_ordered.insert_after(id, (), last.as_ref());
                    last = Some(id);
                }
            }
            selected_tag_ids.sync_order_from(&snapshot_ordered);
        }
        // 8. Compute is_selected_match_display_order and initialise sync_locked.
        //    sync_locked starts true and is clamped to (sync_locked AND is_selected_match) below.
        let filter_query = String::new();
        // Start color counter at number of stored tags so sequential tags get distinct colors.
        let color_counter = stored_tags.len() as u8;
        let mut list = Self {
            store,
            tags_by_id,
            display_tag_ids,
            filtered_display_tag_ids: Vec::new(),
            selected_tag_ids,
            filter_query,
            display_order_unsaved: false,
            color_counter,
            name_without_extension,
            extension,
            initial_file_name,
            segment_start,
            unread,
            segment_end,
            comment,
            markers,
            is_selected_match_display_order: false,
            sync_locked: true,
        };
        list.rebuild_filtered_display_tag_ids();
        list.update_is_selected_match_display_order();
        log::info!(
            "TagList::new_with_lock snapshot: name={} ext={} initial={:?}",
            list.name_without_extension,
            list.extension,
            list.initial_file_name
        );
        list
    }

    /// Set the filter query. Empty string shows all tags. Matching is case-insensitive and "contains".
    pub fn set_filter(&mut self, query: impl Into<String>) {
        self.filter_query = query.into();
        self.rebuild_filtered_display_tag_ids();
    }

    /// Current filter query (for binding the search bar).
    pub fn filter_query(&self) -> &str {
        self.filter_query.as_str()
    }

    /// Tag ids that pass the current text filter (case-insensitive contains on tag name), in display order.
    pub fn filtered_display_tag_ids(&self) -> &[TagId] {
        &self.filtered_display_tag_ids
    }

    /// Tag id whose tag name has the greatest length among filtered display tags. Used to size the tag grid by the longest chip.
    pub fn longest_display_tag_id(&self) -> Option<TagId> {
        self.filtered_display_tag_ids
            .iter()
            .filter_map(|id| self.tags_by_id.get(id))
            .max_by_key(|t| t.tag().len())
            .map(|t| t.id())
    }

    /// Index of the tag in the checked-tags order (file name panel order). Returns `None` if the tag is not checked.
    pub fn checked_index_of(&self, tag_id: TagId) -> Option<usize> {
        self.checked_ids_in_selected_order()
            .iter()
            .position(|&id| id == tag_id)
    }

    /// Tag ID at the given index in checked order (same as [Self::file_snapshot](Self::file_snapshot)().tags()).
    /// Returns `None` if index is out of range.
    pub fn checked_tag_id_at(&self, index: usize) -> Option<TagId> {
        self.checked_ids_in_selected_order().get(index).copied()
    }

    /// Look up a tag by id.
    pub fn get_tag(&self, id: TagId) -> Option<&Tag> {
        self.tags_by_id.get(&id)
    }

    /// Toggle the tag with the given id. No-op if id not found.
    ///
    /// A tag whose name a file name cannot hold as that tag ([`tag_name_problem`]) is not checked:
    /// one stored before such names were refused (#421) would break the clip's name. Returns
    /// whether the tag changed.
    pub fn toggle_by_id(&mut self, id: TagId) -> bool {
        let refused = self
            .tags_by_id
            .get(&id)
            .is_some_and(|tag| !tag.is_checked() && !is_allowed_tag_name(tag.tag()));
        if refused {
            log::warn!("TagList: not checking a tag a file name cannot hold");
            return false;
        }
        self.restore_toggle_by_id(id)
    }

    /// [`Self::toggle_by_id`] without its refusal, for undo and redo: they put back a state the
    /// clip had (a tag its file name already held, #421), never a new one.
    pub fn restore_toggle_by_id(&mut self, id: TagId) -> bool {
        let Some(tag) = self.tags_by_id.get_mut(&id) else {
            return false;
        };
        tag.toggle();
        self.update_is_selected_match_display_order();
        true
    }

    /// Check or uncheck the tag named `name` (case-insensitive), as a click in the tag panel
    /// would. Checking a name the list does not have yet adds it as a new, checked, saved tag
    /// with the lowest priority: last in the tag panel and last among the file name's tags.
    /// The clip has the tag also when its name holds it in other capitals than the folder does.
    /// `false` when that new tag could not be saved to the folder's tag file (#633).
    pub fn set_checked_by_name(&mut self, name: &str, checked: bool) -> bool {
        if !checked {
            let on_the_clip: Vec<TagId> = self
                .tags_by_id
                .values()
                .filter(|t| t.is_checked() && super::same_tag_name(t.tag(), name))
                .map(Tag::id)
                .collect();
            for id in on_the_clip {
                self.toggle_by_id(id);
            }
            return true;
        }
        if self.has_checked_tag_with_name(name) {
            return true;
        }
        match self.tag_id_by_name(name) {
            Some(id) => {
                self.toggle_by_id(id);
            }
            // Saved right away, like a tag created in the search bar: an unsaved tag is listed
            // first, and this one belongs last.
            None => {
                let Some(id) = self.insert_new_tag(name, Position::Last) else {
                    return true;
                };
                let saved = match self.save_tag(id) {
                    Ok(()) => true,
                    Err(e) => {
                        log::error!("TagList: could not save the new tag {name:?}: {e}");
                        false
                    }
                };
                // Now stored, it leaves the unsaved section at the top of the panel.
                self.rebuild_filtered_display_tag_ids();
                return saved;
            }
        }
        true
    }

    /// Starred stored tags that match the search filter, sorted by name.
    /// Used by the starred tags panel shown between the search bar and tag grid.
    pub fn starred_tags_in_display_order(&self) -> Vec<&Tag> {
        let mut tags: Vec<&Tag> = self
            .display_tag_ids
            .iter()
            .filter_map(|(id, _, _)| self.tags_by_id.get(id))
            .filter(|t| t.is_starred() && self.tag_matches_filter(t))
            .collect();
        tags.sort_by_key(|a| a.tag().to_lowercase());
        tags
    }

    /// Save a tag to the store: find by id, then upsert in the DB (insert or update name/color/order).
    /// For a tag not yet stored: set stored=true, assign random color, save to DB, update the in-list tag.
    pub fn save_tag(&mut self, id: TagId) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        let (text, stored_already, color_index, starred) = self
            .tags_by_id
            .get(&id)
            .map(|t| {
                (
                    t.tag().to_string(),
                    t.is_stored(),
                    t.color_index(),
                    t.is_starred(),
                )
            })
            .ok_or_else(|| {
                Box::new(std::io::Error::new(
                    std::io::ErrorKind::NotFound,
                    "tag not found",
                )) as Box<dyn std::error::Error + Send + Sync>
            })?;
        let order = self.display_tag_ids.get_order(&id).unwrap_or(0);

        let color_index = match stored_already {
            true => color_index,
            false => self.next_color_index(),
        };

        let st = StoredTag::with_all(id.0, &text, order, starred);
        self.store.save_tag(st, color_index)?;
        if let Some(tag) = self.tags_by_id.get_mut(&id) {
            tag.set_stored(true);
            tag.set_color_index(color_index);
        }
        // A tag that was stored is on its line in the file: a star does not write over an order
        // changed there since (by another window, by hand).
        if !stored_already || self.display_order_unsaved {
            self.save_order_after_tag();
        }
        // Saved tags move from the unsaved section to the stored one.
        self.rebuild_filtered_display_tag_ids();
        Ok(())
    }

    /// Save a tag to the store only if it is not stored yet (Enter / the save button).
    /// Returns `true` when it was saved now, `false` when it was already stored (nothing is
    /// written), so a caller records an undo step only for a real save.
    pub fn save_tag_once(
        &mut self,
        id: TagId,
    ) -> Result<bool, Box<dyn std::error::Error + Send + Sync>> {
        let stored = self
            .tags_by_id
            .get(&id)
            .ok_or_else(|| {
                Box::new(std::io::Error::new(
                    std::io::ErrorKind::NotFound,
                    "tag not found",
                )) as Box<dyn std::error::Error + Send + Sync>
            })?
            .is_stored();
        if stored {
            return Ok(false);
        }
        self.save_tag(id)?;
        Ok(true)
    }

    /// Reorders tags (file name panel): place `moved_id` at `index` in the checked (selected) list. Index is in the checked-only view; order is changed only in [selected_tag_ids].
    /// When `sync_locked` is true, the new order is immediately persisted to display/DB as well.
    /// `false` when that persisting failed (a read-only tag file, #633); the new order stands in
    /// the list.
    pub fn reorder_tag_to_index(&mut self, moved_id: TagId, index: usize) -> bool {
        let was_locked = self.sync_locked;
        let checked = self.checked_ids_in_selected_order();
        if !checked.contains(&moved_id) {
            return true;
        }
        if checked.iter().position(|&id| id == moved_id) == Some(index) {
            return true;
        }
        self.selected_tag_ids.remove(&moved_id);
        let checked_after: Vec<TagId> = checked.into_iter().filter(|id| *id != moved_id).collect();
        if index == 0 {
            // Place before everything (None anchor = absolute first in collection).
            self.selected_tag_ids.insert_before(moved_id, (), None);
        } else if index < checked_after.len() {
            self.selected_tag_ids
                .insert_before(moved_id, (), Some(&checked_after[index]));
        } else if let Some(last) = checked_after.last() {
            // Append after the last checked tag (not insert_before(None) which goes to the front).
            self.selected_tag_ids.insert_after(moved_id, (), Some(last));
        } else {
            self.selected_tag_ids.insert_before(moved_id, (), None);
        }
        let mut saved = true;
        if was_locked {
            if let Err(e) = self.save_selected_order() {
                log::error!("reorder locked: failed to persist display order: {}", e);
                saved = false;
            }
        }
        self.update_is_selected_match_display_order();
        saved
    }

    /// Build a FileSnapshot from checked (selected) tags in [selected_tag_ids] order (file name panel order).
    pub fn file_snapshot(&self) -> FileSnapshot {
        let tags: Vec<String> = self
            .checked_ids_in_selected_order()
            .iter()
            .filter_map(|id| self.tags_by_id.get(id))
            .map(|t| t.tag().to_string())
            .collect();
        let mut snap = FileSnapshot::new(
            tags,
            self.name_without_extension.as_str(),
            self.extension.as_str(),
            self.initial_file_name.as_str(),
        );
        snap.set_segment_start(self.segment_start); // Option<f32>
        snap.set_segment_end(self.segment_end); // Option<f32>
        snap.set_comment(self.comment.clone());
        snap.set_markers(self.markers.clone());
        snap.set_unread(self.unread);
        snap
    }

    /// Comment text for the current file.
    pub fn comment(&self) -> &str {
        &self.comment
    }

    /// Update the comment (does not write to disk).
    pub fn set_comment(&mut self, comment: String) {
        self.comment = comment;
    }

    /// Clip markers of the open file, in time order; `None` when the file cannot hold them.
    pub fn markers(&self) -> Option<&[Marker]> {
        self.markers.as_deref()
    }

    /// Replace the clip markers (e.g. with the ones just read from the file).
    pub fn set_markers(&mut self, markers: Option<Vec<Marker>>) {
        self.markers = markers.map(|mut markers| {
            sort_markers(&mut markers);
            markers
        });
    }

    /// The marker with this GUID.
    pub fn marker(&self, guid: &str) -> Option<&Marker> {
        self.markers.as_ref()?.iter().find(|m| m.has_guid(guid))
    }

    /// Add a marker in time order. Does nothing when the file cannot hold markers or one with
    /// the same GUID is there already.
    pub fn add_marker(&mut self, marker: Marker) {
        let Some(markers) = self.markers.as_mut() else {
            return;
        };
        if marker
            .guid
            .as_deref()
            .is_some_and(|g| markers.iter().any(|m| m.has_guid(g)))
        {
            return;
        }
        markers.push(marker);
        sort_markers(markers);
    }

    /// Remove the marker with this GUID; returns it.
    pub fn remove_marker(&mut self, guid: &str) -> Option<Marker> {
        let markers = self.markers.as_mut()?;
        let index = markers.iter().position(|m| m.has_guid(guid))?;
        Some(markers.remove(index))
    }

    /// Change the marker with this GUID, keeping the list in time order. Returns whether it
    /// was found.
    pub fn update_marker(&mut self, guid: &str, change: impl FnOnce(&mut Marker)) -> bool {
        let Some(markers) = self.markers.as_mut() else {
            return false;
        };
        let Some(marker) = markers.iter_mut().find(|m| m.has_guid(guid)) else {
            return false;
        };
        change(marker);
        sort_markers(markers);
        true
    }

    /// Change the marker with this GUID as the editor does: it is theirs from then on, no
    /// longer the AI's ([`Marker::ai`] goes, so a new AI run keeps it; #388). Returns whether
    /// it was the AI's before, `None` when it was not found.
    pub fn edit_marker(&mut self, guid: &str, change: impl FnOnce(&mut Marker)) -> Option<bool> {
        let mut was_ai = None;
        self.update_marker(guid, |m| {
            was_ai = Some(m.ai);
            change(m);
            m.ai = false;
        });
        was_ai
    }

    /// Segment start in seconds, if set.
    pub fn segment_start_secs(&self) -> Option<f32> {
        self.segment_start
    }

    /// Segment end in seconds, if set.
    pub fn segment_end_secs(&self) -> Option<f32> {
        self.segment_end
    }

    /// Set the segment start marker (in seconds). Pass `None` to clear.
    pub fn set_segment_start_secs(&mut self, secs: Option<f32>) {
        self.segment_start = secs;
    }

    /// Set the segment end marker (in seconds). Pass `None` to clear.
    pub fn set_segment_end_secs(&mut self, secs: Option<f32>) {
        self.segment_end = secs;
    }

    /// Returns true if any tag in the list has the given name (case-insensitive exact match).
    pub fn has_tag_with_name(&self, name: &str) -> bool {
        self.tags_by_id
            .values()
            .any(|t| super::same_tag_name(t.tag(), name))
    }

    /// Whether the clip has a tag named `name`, capitals ignored: a clip named with "Night" has it
    /// also when the folder's tag is "night", which is then not checked.
    pub fn has_checked_tag_with_name(&self, name: &str) -> bool {
        self.tags_by_id
            .values()
            .any(|t| t.is_checked() && super::same_tag_name(t.tag(), name))
    }

    /// Whether the folder has a tag named `name`, capitals ignored, also when the clip's own name
    /// holds it in another spelling.
    pub fn has_saved_tag_with_name(&self, name: &str) -> bool {
        self.saved_tag_named(name).is_some()
    }

    /// Create a new unsaved tag with the given name, insert it at the front of both display and
    /// selected collections, mark it checked=true. Returns the new tag's id.
    /// Returns None if a tag with this name already exists (case-insensitive), or if the name
    /// is not [allowed](is_allowed_tag_name).
    pub fn create_new_tag(&mut self, name: impl Into<String>) -> Option<TagId> {
        self.insert_new_tag(name, Position::First)
    }

    /// [`Self::create_new_tag`], placed first or last in both collections.
    fn insert_new_tag(&mut self, name: impl Into<String>, position: Position) -> Option<TagId> {
        let name = name.into();
        if self.has_tag_with_name(&name) {
            return None;
        }
        if !is_allowed_tag_name(&name) {
            log::warn!("TagList: not creating the tag {name:?}: a file name cannot hold it");
            return None;
        }
        let id = TagId::new();
        let tag = Tag::with_id_order_checked(id, &name, 0, false, 0, true);
        self.tags_by_id.insert(id, tag);
        match position {
            Position::First => {
                self.display_tag_ids.insert_before(id, (), Option::None);
                self.selected_tag_ids.insert_before(id, (), Option::None);
            }
            Position::Last => {
                let last_display = self.display_tag_ids.iter().last().map(|(k, _, _)| *k);
                self.display_tag_ids
                    .insert_after(id, (), last_display.as_ref());
                let last_selected = self.selected_tag_ids.iter().last().map(|(k, _, _)| *k);
                self.selected_tag_ids
                    .insert_after(id, (), last_selected.as_ref());
            }
        }

        let order = self.display_tag_ids.get_order(&id).unwrap_or(0);
        let tag = self.tags_by_id.get_mut(&id).unwrap();
        tag.set_order(order);
        self.rebuild_filtered_display_tag_ids();
        self.update_is_selected_match_display_order();
        Some(id)
    }

    /// Reinitialize the tag list from a snapshot, preserving the current store.
    /// Used by PasteTagsCommand to undo/redo paste operations.
    ///
    /// The markers stay as they are: they are not tags, and a paste (or its undo) must not bring
    /// back the markers the file had when it happened.
    pub fn reinitialize_from_snapshot(&mut self, snapshot: FileSnapshot) {
        let markers = self.markers.take();
        *self = TagList::new(self.store.clone(), snapshot);
        self.markers = markers;
    }

    /// Capture all data needed to undo a delete for the tag with the given id.
    /// Returns (name, color_index, was_stored, was_starred, was_checked, sort_order,
    /// selected_order): `sort_order` is the key in the grid order, `selected_order` the key in the
    /// file name order (the two differ once the name's tag order differs from the grid's).
    /// Returns None if the tag is not found.
    #[allow(clippy::type_complexity)]
    pub fn capture_delete_data(
        &self,
        id: TagId,
    ) -> Option<(String, u8, bool, bool, bool, i64, i64)> {
        let tag = self.tags_by_id.get(&id)?;
        let sort_order = self.display_tag_ids.get_order(&id).unwrap_or(0);
        let selected_order = self.selected_tag_ids.get_order(&id).unwrap_or(sort_order);
        Some((
            tag.tag().to_string(),
            tag.color_index(),
            tag.is_stored(),
            tag.is_starred(),
            tag.is_checked(),
            sort_order,
            selected_order,
        ))
    }

    /// Restore a tag that was previously deleted. Inserts back into the store (if stored) and
    /// both ordered collections, each with the key it had (`sort_order` in the grid order,
    /// `selected_order` in the file name order).
    #[allow(clippy::too_many_arguments)]
    pub fn restore_deleted_tag(
        &mut self,
        tag_id: TagId,
        tag_name: &str,
        color_index: u8,
        was_stored: bool,
        was_starred: bool,
        was_checked: bool,
        sort_order: i64,
        selected_order: i64,
    ) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        if was_stored {
            let st = StoredTag::with_all(tag_id.0, tag_name, sort_order, was_starred);
            self.store.save_tag(st, color_index)?;
        }
        let mut tag = Tag::with_id_order_checked(
            tag_id,
            tag_name,
            color_index,
            was_stored,
            sort_order,
            was_checked,
        );
        tag.set_starred(was_starred);
        self.tags_by_id.insert(tag_id, tag);
        self.display_tag_ids.insert(tag_id, (), sort_order);
        self.selected_tag_ids.insert(tag_id, (), selected_order);
        if was_stored {
            self.save_order_after_tag();
        }
        self.rebuild_filtered_display_tag_ids();
        self.update_is_selected_match_display_order();
        Ok(())
    }

    /// The name of the checked tag just before `id` in the file name order, `None` when `id` is
    /// first or not in the list. Where [`Self::restore_unsaved_tag`] puts a tag back (#619).
    pub fn checked_name_before(&self, id: TagId) -> Option<String> {
        let mut before = None;
        for (other, _, _) in self.selected_tag_ids.iter() {
            if *other == id {
                return before;
            }
            if let Some(tag) = self.tags_by_id.get(other).filter(|t| t.is_checked()) {
                before = Some(tag.tag().to_string());
            }
        }
        None
    }

    /// The id of the tag named exactly `name` (capitals included), saved or not. Unlike
    /// [`Self::tag_id_by_name`], a tag that differs only in capitals is never taken: a folder can
    /// hold "Rough" beside a clip's own "rough", and an undo step must find its own (#619).
    /// A tag on screen is picked before any other of that name (panel order); the rest are looked
    /// through after (#637).
    pub fn tag_id_named_exactly(&self, name: &str) -> Option<TagId> {
        self.display_tag_ids
            .iter()
            .filter_map(|(id, _, _)| self.tags_by_id.get(id))
            .chain(self.tags_by_id.values())
            .find(|t| t.tag() == name)
            .map(|t| t.id())
    }

    /// `id` when the list has it, else the tag named exactly `name`, else `id`. A list built
    /// again gives a tag that is only in the clip's name a new id, and saving it in between makes
    /// it a folder tag: an undo step that held its old id follows it by name (#619, #627).
    pub fn follow(&self, id: TagId, name: &str) -> TagId {
        if self.tags_by_id.contains_key(&id) {
            return id;
        }
        self.tag_id_named_exactly(name).unwrap_or(id)
    }

    /// Put back a checked tag that is only in the clip's name (not one of the folder's tags) into
    /// a list built without it: right after the tag named `after` in the name and in the grid, or
    /// first when there is no such tag (#619). Returns false, changing nothing, when the list
    /// already has the id or a tag of exactly that name (a folder tag differing only in capitals
    /// can sit beside it, as when the list is built from the name).
    pub fn restore_unsaved_tag(&mut self, id: TagId, name: &str, after: Option<&str>) -> bool {
        if self.tags_by_id.contains_key(&id) || self.tags_by_id.values().any(|t| t.tag() == name) {
            return false;
        }
        let anchor = after.and_then(|after| self.tag_id_by_name(after));
        let tag = Tag::with_id_order_checked(id, name, 0, false, 0, true);
        self.tags_by_id.insert(id, tag);
        self.display_tag_ids.insert_after(id, (), anchor.as_ref());
        self.selected_tag_ids.insert_after(id, (), anchor.as_ref());
        let order = self.display_tag_ids.get_order(&id).unwrap_or(0);
        if let Some(t) = self.tags_by_id.get_mut(&id) {
            t.set_order(order);
        }
        self.rebuild_filtered_display_tag_ids();
        self.update_is_selected_match_display_order();
        true
    }

    /// Create a new unsaved tag with a specific id (for redo of CreateTagCommand so the UUID
    /// is stable across redo). Returns false if a tag with that name already exists.
    pub fn create_tag_with_id(&mut self, id: TagId, name: impl Into<String>) -> bool {
        let name = name.into();
        if self.has_tag_with_name(&name) {
            return false;
        }
        let tag = Tag::with_id_order_checked(id, &name, 0, false, 0, true);
        self.tags_by_id.insert(id, tag);
        self.display_tag_ids.insert_before(id, (), None);
        self.selected_tag_ids.insert_before(id, (), None);
        let order = self.display_tag_ids.get_order(&id).unwrap_or(0);
        if let Some(t) = self.tags_by_id.get_mut(&id) {
            t.set_order(order);
        }
        self.rebuild_filtered_display_tag_ids();
        self.update_is_selected_match_display_order();
        true
    }

    /// Save a tag to the store with a forced color index (used by CreateTagCommand::redo to
    /// preserve the original color across undo/redo cycles).
    pub fn save_tag_with_color(
        &mut self,
        id: TagId,
        color_index: u8,
    ) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        let (text, starred) = self
            .tags_by_id
            .get(&id)
            .map(|t| (t.tag().to_string(), t.is_starred()))
            .ok_or_else(|| {
                Box::new(std::io::Error::new(
                    std::io::ErrorKind::NotFound,
                    "tag not found",
                )) as Box<dyn std::error::Error + Send + Sync>
            })?;
        let order = self.display_tag_ids.get_order(&id).unwrap_or(0);
        let st = StoredTag::with_all(id.0, &text, order, starred);
        self.store.save_tag(st, color_index)?;
        if let Some(t) = self.tags_by_id.get_mut(&id) {
            t.set_stored(true);
            t.set_color_index(color_index);
        }
        self.save_order_after_tag();
        // Saved tags move from the unsaved section to the stored one.
        self.rebuild_filtered_display_tag_ids();
        Ok(())
    }

    /// Remove a stored tag from the DB and mark it as unsaved in memory (for SaveTagCommand undo).
    pub fn unsave_tag(
        &mut self,
        id: TagId,
    ) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        if self.tags_by_id.get(&id).is_some_and(|t| t.is_stored()) {
            self.store.remove_stored_tag_by_id(id.0)?;
        }
        if let Some(t) = self.tags_by_id.get_mut(&id) {
            t.set_stored(false);
        }
        self.rebuild_filtered_display_tag_ids();
        Ok(())
    }

    /// Remove a stored tag by tag id from the store and from the in-memory list. No-op for snapshot-only tags (use save to add them first).
    pub fn remove_stored_tag_by_id(
        &mut self,
        id: TagId,
    ) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        if self.tags_by_id.get(&id).is_some_and(|t| t.is_stored()) {
            self.store.remove_stored_tag_by_id(id.0)?;
        }
        self.tags_by_id.remove(&id);
        self.display_tag_ids.remove(&id);
        self.selected_tag_ids.remove(&id);
        self.rebuild_filtered_display_tag_ids();
        self.update_is_selected_match_display_order();
        Ok(())
    }

    // --- Sync helpers ---

    /// Sync Up: apply the order from `selected_tag_ids` (file name panel) onto
    /// `display_tag_ids` (grid/DB), persist to the store, then rebuild the grid cache. A refused
    /// save changes nothing: an order left here would be written by the next save (#769).
    pub fn sync_selected_to_display(
        &mut self,
    ) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        let (before, unsaved_before) = (self.display_tag_ids.clone(), self.display_order_unsaved);
        let synced = self.save_selected_order();
        if synced.is_err() {
            self.display_tag_ids = before;
            self.display_order_unsaved = unsaved_before;
        }
        synced
    }

    /// Give the grid the file name's order and save it. A refused order stands in the list, as a
    /// locked drag needs it (#633).
    fn save_selected_order(&mut self) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        self.display_tag_ids.sync_order_from(&self.selected_tag_ids);
        self.persist_display_order()?;
        self.rebuild_filtered_display_tag_ids();
        self.update_is_selected_match_display_order();
        Ok(())
    }

    /// The tag orders and the lock now (for [`Self::restore_order_state`]).
    pub fn order_state(&self) -> TagOrderState {
        let names = |c: &OrderedCollection<TagId, ()>| -> Vec<String> {
            c.iter()
                .filter_map(|(id, _, _)| self.tags_by_id.get(id))
                .map(|t| t.tag().to_string())
                .collect()
        };
        TagOrderState {
            display: names(&self.display_tag_ids),
            selected: names(&self.selected_tag_ids),
            sync_locked: self.sync_locked,
        }
    }

    /// Undo or redo a step from the orders and the lock `from` to `to` (see [`Self::order_state`]),
    /// saving the grid's order when it changes or is not on disk yet. Tags that are not in the list
    /// any more are skipped, and tags the state does not know stay where they are. When the save is
    /// refused, a step that changes the grid's order (Sync up) fails and changes nothing. The others
    /// (Sync down, the lock) need no save, so they go through (#761): the order stands in the list
    /// as after a refused drag, and the caller says so when it was on disk before
    /// ([`Self::order_unsaved`]).
    pub fn restore_order_state(
        &mut self,
        from: &TagOrderState,
        to: TagOrderState,
    ) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        let wanted = |names: &[String]| -> OrderedCollection<TagId, ()> {
            let mut wanted = OrderedCollection::new();
            let ids = names.iter().filter_map(|name| {
                self.tags_by_id
                    .iter()
                    .find(|(_, t)| t.tag() == name)
                    .map(|(id, _)| *id)
            });
            for (i, id) in ids.enumerate() {
                wanted.insert(id, (), i as OrderKey);
            }
            wanted
        };
        let (display, selected) = (wanted(&to.display), wanted(&to.selected));
        let ids = |c: &OrderedCollection<TagId, ()>| -> Vec<TagId> {
            c.iter().map(|(id, _, _)| *id).collect()
        };
        let (before, unsaved_before) = (self.display_tag_ids.clone(), self.display_order_unsaved);
        self.display_tag_ids.sync_order_from(&display);
        if unsaved_before || ids(&self.display_tag_ids) != ids(&before) {
            if let Err(e) = self.persist_display_order() {
                if from.display != to.display {
                    self.display_tag_ids = before;
                    self.display_order_unsaved = unsaved_before;
                    return Err(e);
                }
                log::error!("tag order not saved: {e}");
            }
        }
        self.selected_tag_ids.sync_order_from(&selected);
        self.rebuild_filtered_display_tag_ids();
        self.update_is_selected_match_display_order();
        self.set_sync_locked(to.sync_locked);
        Ok(())
    }

    /// Sync Down: apply the order from `display_tag_ids` (grid/DB) onto
    /// `selected_tag_ids` (file name panel). No DB write needed.
    pub fn sync_display_to_selected(&mut self) {
        self.selected_tag_ids.sync_order_from(&self.display_tag_ids);
        self.update_is_selected_match_display_order();
    }

    /// Returns `true` if the checked tags have the same relative order in both
    /// `display_tag_ids` (grid/DB) and `selected_tag_ids` (file name panel).
    pub fn is_selected_order_same_as_display_order(&self) -> bool {
        let in_display: Vec<TagId> = self
            .display_tag_ids
            .iter()
            .map(|(id, _, _)| *id)
            .filter(|id| self.tags_by_id.get(id).is_some_and(|t| t.is_checked()))
            .collect();
        let in_selected = self.checked_ids_in_selected_order();
        in_display == in_selected
    }

    /// Recompute `is_selected_match_display_order` and clamp `sync_locked`:
    /// if the orders diverge, `sync_locked` is forced to false.
    /// Call after every mutation to `selected_tag_ids`, `display_tag_ids`, or checked state.
    fn update_is_selected_match_display_order(&mut self) {
        self.is_selected_match_display_order = self.is_selected_order_same_as_display_order();
        if !self.is_selected_match_display_order {
            self.sync_locked = false;
        }
    }

    /// How wide the widest tag name of the whole list is, by `width`, whatever the filter: the
    /// tag grid is sized by it, so it does not reflow while a search narrows the list. The UI
    /// measures with its font, so a CJK name counts for what it draws (#528). 0 with no tags.
    pub fn widest_tag_name(&self, width: impl Fn(&str) -> f32) -> f32 {
        self.display_tag_ids
            .iter()
            .filter_map(|(id, _, _)| self.tags_by_id.get(id))
            .map(|t| width(t.tag()))
            .fold(0.0, f32::max)
    }

    /// Whether the list has any tag at all, whatever the filter.
    pub fn has_tags(&self) -> bool {
        !self.display_tag_ids.is_empty()
    }

    /// The folder's own tags (the saved ones), in the tag panel's order, whatever the filter:
    /// what "Describe with AI" may suggest from.
    pub fn saved_tag_names(&self) -> Vec<String> {
        self.display_tag_ids
            .iter()
            .filter_map(|(id, _, _)| self.tags_by_id.get(id))
            .filter(|t| t.is_stored())
            .map(|t| t.tag().to_string())
            .collect()
    }

    /// The id of the tag named `name` (case-insensitive), saved or not.
    pub fn tag_id_by_name(&self, name: &str) -> Option<TagId> {
        self.tag_named(name).map(|t| t.id())
    }

    /// The tag named `name`, capitals ignored ([`super::same_tag_name`]). A folder can hold two
    /// tags that differ only in capitals (made before #494, or read from file names): the one
    /// spelled exactly as `name` wins, else the first in the tag panel, so the same tag is picked
    /// on every start (`tags_by_id` has no order).
    fn tag_named(&self, name: &str) -> Option<&Tag> {
        self.tags_by_id
            .values()
            .find(|t| t.tag() == name)
            .or_else(|| {
                self.display_tag_ids
                    .iter()
                    .filter_map(|(id, _, _)| self.tags_by_id.get(id))
                    .find(|t| super::same_tag_name(t.tag(), name))
            })
            .or_else(|| {
                self.tags_by_id
                    .values()
                    .find(|t| super::same_tag_name(t.tag(), name))
            })
    }

    /// The folder's own (saved) tag named `name`, chosen as [`Self::tag_id_by_name`] chooses, also
    /// when the clip's name holds it in another spelling as an unsaved tag.
    pub fn saved_tag_named(&self, name: &str) -> Option<&Tag> {
        let saved = || {
            self.display_tag_ids
                .iter()
                .filter_map(|(id, _, _)| self.tags_by_id.get(id))
                .filter(|t| t.is_stored())
        };
        saved()
            .find(|t| t.tag() == name)
            .or_else(|| saved().find(|t| super::same_tag_name(t.tag(), name)))
    }

    /// Cached result of whether the checked-tag order matches in both collections.
    /// Updated automatically on every mutation; use this in the view instead of recomputing.
    /// All tag names in raw display order (no section sorting, no filter). Test/diagnostic use.
    #[cfg(test)]
    pub fn display_tag_names_ordered(&self) -> Vec<String> {
        self.display_tag_ids
            .iter()
            .filter_map(|(id, _, _)| self.tags_by_id.get(id))
            .map(|t| t.tag().to_string())
            .collect()
    }

    pub fn is_selected_match_display_order(&self) -> bool {
        self.is_selected_match_display_order
    }

    /// Whether lock mode is active: reordering chips immediately syncs to display/DB.
    pub fn sync_locked(&self) -> bool {
        self.sync_locked
    }

    /// Whether moving a tag saves the grid's order (the lock is on) and the tag file refused the
    /// last such save: the order in the list is not the one on disk.
    pub fn order_refused(&self) -> bool {
        self.sync_locked && self.display_order_unsaved
    }

    /// Whether the tag file refused the last save of the grid's order.
    pub fn order_unsaved(&self) -> bool {
        self.display_order_unsaved
    }

    /// Set lock mode. Only takes effect when `is_selected_match_display_order` is true.
    pub fn set_sync_locked(&mut self, locked: bool) {
        if self.is_selected_match_display_order {
            self.sync_locked = locked;
        }
    }

    // --- Star / unstar ---

    /// Flush the current display order for all stored tags to the database.
    fn persist_display_order(&mut self) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        let tag_orders: Vec<(Uuid, i64)> = self
            .display_tag_ids
            .iter()
            .filter_map(|(tid, _, ord)| {
                self.tags_by_id
                    .get(tid)
                    .filter(|t| t.is_stored())
                    .map(|_| (tid.0, ord))
            })
            .collect();
        let saved = self.store.update_tag_orders(&tag_orders);
        self.display_order_unsaved = saved.is_err();
        saved
    }

    /// Save the grid's order after a tag was put into the store. The tag file numbers its tags anew on every
    /// read, so the key the tag was saved with says nothing of its place there (#730). A refused
    /// write here does not undo the tag's save. It is tried again with the next save on this list
    /// (until another clip opens).
    fn save_order_after_tag(&mut self) {
        if let Err(e) = self.persist_display_order() {
            log::error!("tag order not saved: {e}");
        }
    }

    /// Set the star of tag `id` and save it. A refused save leaves the tag as it was: what is
    /// not on disk is not in the list either, so a second try is not taken for done (#728).
    fn save_starred(
        &mut self,
        id: TagId,
        starred: bool,
    ) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        if let Some(tag) = self.tags_by_id.get_mut(&id) {
            tag.set_starred(starred);
        }
        let saved = self.save_tag(id);
        if saved.is_err() {
            if let Some(tag) = self.tags_by_id.get_mut(&id) {
                tag.set_starred(!starred);
            }
        }
        saved
    }

    /// Star a stored tag: set `starred = true` and persist the flag.
    /// Does not change the tag's position in either ordered collection —
    /// the grid sorts starred tags to the top visually via `rebuild_filtered_display_tag_ids`.
    pub fn star_tag(&mut self, id: TagId) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        let (is_stored, already_starred) = self
            .tags_by_id
            .get(&id)
            .map(|t| (t.is_stored(), t.is_starred()))
            .ok_or_else(|| {
                Box::new(std::io::Error::new(
                    std::io::ErrorKind::NotFound,
                    "tag not found",
                )) as Box<dyn std::error::Error + Send + Sync>
            })?;
        if !is_stored {
            return Err(Box::new(std::io::Error::new(
                std::io::ErrorKind::InvalidInput,
                "cannot star an unsaved tag",
            )));
        }
        if already_starred {
            return Ok(());
        }
        self.save_starred(id, true)
    }

    /// Unstar a stored tag: set `starred = false` and persist the flag.
    /// Does not change the tag's position in either ordered collection.
    pub fn unstar_tag(
        &mut self,
        id: TagId,
    ) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        let (is_stored, already_unstarred) = self
            .tags_by_id
            .get(&id)
            .map(|t| (t.is_stored(), !t.is_starred()))
            .ok_or_else(|| {
                Box::new(std::io::Error::new(
                    std::io::ErrorKind::NotFound,
                    "tag not found",
                )) as Box<dyn std::error::Error + Send + Sync>
            })?;
        if !is_stored {
            return Err(Box::new(std::io::Error::new(
                std::io::ErrorKind::InvalidInput,
                "cannot unstar an unsaved tag",
            )));
        }
        if already_unstarred {
            return Ok(());
        }
        self.save_starred(id, false)
    }
}

/// Whether `name` holds a character no file name can (`\\ / : * ? " < > |` on Windows; `/`
/// moves a file into a folder elsewhere) or a control character. The one rule for a name typed
/// for a file and for a tag, which becomes part of a file name.
pub fn has_forbidden_file_name_char(name: &str) -> bool {
    name.chars().any(|c| {
        matches!(c, '\\' | '/' | ':' | '*' | '?' | '"' | '<' | '>' | '|') || c.is_control()
    })
}

/// Why `name` cannot be a tag, if it cannot: a tag becomes part of the clip's file name and
/// must read back from it as the same tag.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TagNameProblem {
    /// A character no file name can hold (#418).
    BadCharacter,
    /// A `.`, which separates the tags in a file name: "v1.2" reads back as "v1" and "2" (#420).
    Dot,
    /// It reads as an in or out point older versions wrote into names (`in_00_00_07`), so the
    /// clip reads back without it (#428).
    InOutPoint,
}

/// Why `name` cannot be a tag; `None` when it can.
pub fn tag_name_problem(name: &str) -> Option<TagNameProblem> {
    if has_forbidden_file_name_char(name) {
        Some(TagNameProblem::BadCharacter)
    } else if name.contains('.') {
        Some(TagNameProblem::Dot)
    } else if super::file_snapshot::is_name_in_out_part(name.trim()) {
        Some(TagNameProblem::InOutPoint)
    } else {
        None
    }
}

/// Whether `name` can be a tag ([`tag_name_problem`] finds nothing).
pub fn is_allowed_tag_name(name: &str) -> bool {
    tag_name_problem(name).is_none()
}

/// Where [`TagList::insert_new_tag`] puts a new tag.
#[derive(Clone, Copy)]
enum Position {
    First,
    Last,
}

#[cfg(test)]
mod tests {
    use uuid::Uuid;

    use super::StoredTag;
    use crate::db::fake_app_storage::FakeAppStorage;

    use super::*;

    /// A folder with the stored tags `pick`, `wide`, and a file named `wide.Zork`: `Zork` is unsaved.
    fn list_with_unsaved_zork() -> TagList<FakeAppStorage> {
        let store = FakeAppStorage::new()
            .add_stored_tag(StoredTag::with_all(Uuid::new_v4(), "pick", 1, false), 0)
            .add_stored_tag(StoredTag::with_all(Uuid::new_v4(), "wide", 2, false), 1);
        let snapshot = FileSnapshot::new(
            vec!["wide".to_string(), "Zork".to_string()],
            "file",
            "mp4",
            "file.mp4",
        );
        TagList::new(store, snapshot)
    }

    fn stored_flags(list: &TagList<FakeAppStorage>) -> Vec<bool> {
        list.filtered_display_tag_ids()
            .iter()
            .map(|&id| list.get_tag(id).unwrap().is_stored())
            .collect()
    }

    /// The unsaved tags come first in the filtered order, whatever the save/unsave history
    /// (the tag grid groups them under their own caption).
    fn assert_unsaved_first(list: &TagList<FakeAppStorage>, when: &str) {
        let flags = stored_flags(list);
        let unsaved = flags.iter().take_while(|stored| !**stored).count();
        assert!(
            flags[unsaved..].iter().all(|stored| *stored),
            "{when}: unsaved tags are not all first: stored flags {flags:?}"
        );
    }

    /// #642: the snapshot the open clip is saved from keeps the spelling it was opened under,
    /// so leaving it unchanged keeps its name; a tag change builds the name anew.
    #[test]
    fn the_open_clip_is_saved_under_its_own_spelling_until_changed() {
        let mut list = TagList::new(
            FakeAppStorage::new(),
            FileSnapshot::parse("Food. Goat. clip.mp4"),
        );
        assert_eq!(
            list.file_snapshot().file_name_to_save(),
            "Food. Goat. clip.mp4"
        );
        let goat = list.tag_id_by_name("Goat").expect("the name's tag");
        list.toggle_by_id(goat);
        assert_eq!(list.file_snapshot().file_name_to_save(), "Food.clip.mp4");
    }

    /// #494: a tag name in other capitals is the same tag in any alphabet, not only A–Z: "лес"
    /// finds "Лес", is not created next to it, and checks it.
    #[test]
    fn a_tag_name_in_other_capitals_is_the_same_tag_in_any_alphabet() {
        let store = FakeAppStorage::new()
            .add_stored_tag(StoredTag::with_all(Uuid::new_v4(), "Лес", 1, false), 0)
            .add_stored_tag(StoredTag::with_all(Uuid::new_v4(), "Été", 2, false), 1)
            .add_stored_tag(StoredTag::with_all(Uuid::new_v4(), "Forest", 3, false), 2)
            .add_stored_tag(StoredTag::with_all(Uuid::new_v4(), "ΔΡΟΜΟΣ", 4, false), 3);
        let mut list = TagList::new(store, FileSnapshot::new(vec![], "file", "mp4", "file.mp4"));
        let count = list.display_tag_names_ordered().len();
        for (typed, existing) in [
            ("лес", "Лес"),
            ("ЛЕС", "Лес"),
            ("été", "Été"),
            ("forest", "Forest"),
            ("δρομος", "ΔΡΟΜΟΣ"),
        ] {
            assert!(list.has_tag_with_name(typed), "{typed}");
            assert!(list.create_new_tag(typed).is_none(), "{typed}");
            let id = list.tag_id_by_name(typed).expect(typed);
            assert_eq!(list.get_tag(id).expect(typed).tag(), existing);
        }
        list.set_checked_by_name("лес", true);
        let id = list.tag_id_by_name("Лес").expect("Лес");
        assert!(list.get_tag(id).expect("Лес").is_checked());
        assert_eq!(
            list.display_tag_names_ordered().len(),
            count,
            "no second tag"
        );
        assert!(
            !list.has_tag_with_name("лесок"),
            "a longer name is another tag"
        );
    }

    /// #839: a clip named with "Лес" has the folder's tag "лес", though that one is not checked.
    #[test]
    fn a_tag_in_the_clips_name_in_other_capitals_counts_as_on_the_clip_and_in_the_folder() {
        let store = FakeAppStorage::new()
            .add_stored_tag(StoredTag::with_all(Uuid::new_v4(), "лес", 1, false), 0)
            .add_stored_tag(StoredTag::with_all(Uuid::new_v4(), "wide", 2, false), 1);
        let list = TagList::new(store, FileSnapshot::parse("Лес.Zork.clip.mp4"));
        for (name, on_the_clip, in_the_folder) in [
            ("лес", true, true),
            ("Лес", true, true),
            ("WIDE", false, true),
            ("zork", true, false),
            ("night", false, false),
        ] {
            assert_eq!(list.has_checked_tag_with_name(name), on_the_clip, "{name}");
            assert_eq!(list.has_saved_tag_with_name(name), in_the_folder, "{name}");
        }
    }

    /// #845: the folder's own tag is found also while the clip's name holds it in other capitals,
    /// and of two saved ones the one spelled as the name.
    #[test]
    fn a_saved_tag_is_found_past_the_clips_own_spelling() {
        let store = FakeAppStorage::new()
            .add_stored_tag(StoredTag::with_all(Uuid::new_v4(), "лес", 1, false), 0)
            .add_stored_tag(StoredTag::with_all(Uuid::new_v4(), "wide", 2, false), 1)
            .add_stored_tag(StoredTag::with_all(Uuid::new_v4(), "Wide", 3, false), 2);
        let list = TagList::new(store, FileSnapshot::parse("Лес.Zork.clip.mp4"));
        for (name, found) in [
            ("Лес", Some("лес")),
            ("Wide", Some("Wide")),
            ("WIDE", Some("wide")),
            ("Zork", None),
        ] {
            assert_eq!(list.saved_tag_named(name).map(Tag::tag), found, "{name}");
        }
    }

    /// #494: of two tags that differ only in capitals (made before the fix), a name finds the one
    /// spelled exactly so, else the first in the tag panel, the same one every time.
    #[test]
    fn of_two_tags_differing_only_in_capitals_a_name_finds_the_same_one_every_time() {
        let (upper, lower) = (Uuid::new_v4(), Uuid::new_v4());
        let store = FakeAppStorage::new()
            .add_stored_tag(StoredTag::with_all(upper, "Лес", 1, false), 0)
            .add_stored_tag(StoredTag::with_all(lower, "лес", 2, false), 1);
        let list = TagList::new(store, FileSnapshot::new(vec![], "file", "mp4", "file.mp4"));
        let id_of = |name: &str| {
            list.tag_id_by_name(name)
                .map(|id| list.get_tag(id).expect(name).tag().to_string())
        };
        assert_eq!(id_of("Лес").as_deref(), Some("Лес"));
        assert_eq!(id_of("лес").as_deref(), Some("лес"));
        let first = list.display_tag_names_ordered().into_iter().next();
        assert_eq!(
            id_of("ЛЕС"),
            first,
            "neither spelled so: the first in the panel"
        );
    }

    /// #418: a tag with a character a file name cannot hold ("AC/DC" would move the clip into
    /// a folder `AC`) is never created, typed or suggested.
    #[test]
    fn a_tag_a_file_name_cannot_hold_is_not_created() {
        let mut list = list_with_unsaved_zork();
        for name in ["AC/DC", "a\\b", "why?", "x:y", "tab\tname"] {
            assert!(!is_allowed_tag_name(name), "{name}");
            assert!(list.create_new_tag(name).is_none(), "{name}");
            list.set_checked_by_name(name, true);
            assert!(!list.has_tag_with_name(name), "{name}");
        }
        // #420: a dot separates the tags in a file name.
        for name in ["v1.2", "Mr. Smith", ".hidden"] {
            assert!(!is_allowed_tag_name(name), "{name}");
            assert!(list.create_new_tag(name).is_none(), "{name}");
            list.set_checked_by_name(name, true);
            assert!(!list.has_tag_with_name(name), "{name}");
        }
        // #428: a name read as an old in/out point.
        for name in ["in_00_00_07", "out_01_02_03"] {
            assert_eq!(
                tag_name_problem(name),
                Some(TagNameProblem::InOutPoint),
                "{name}"
            );
            assert!(list.create_new_tag(name).is_none(), "{name}");
            assert!(
                FileSnapshot::parse(&format!("{name}.clip.mp4"))
                    .tags()
                    .is_empty(),
                "why: it does not read back as a tag"
            );
        }
        assert!(is_allowed_tag_name("in_take"));
        assert!(is_allowed_tag_name("Rock & Roll"));
        assert!(is_allowed_tag_name("Кадр 2"));
        assert!(list.create_new_tag("Rock & Roll").is_some());
    }

    /// #421: a tag stored before #418/#420/#428 with a name a file name cannot hold as that tag
    /// is never checked; unchecking still works.
    #[test]
    fn a_stored_tag_a_file_name_cannot_hold_is_not_checked() {
        let store = FakeAppStorage::new()
            .add_stored_tag(StoredTag::with_all(Uuid::new_v4(), "AC/DC", 1, false), 0)
            .add_stored_tag(StoredTag::with_all(Uuid::new_v4(), "v1.2", 2, false), 1)
            .add_stored_tag(StoredTag::with_all(Uuid::new_v4(), "pick", 3, false), 2);
        let mut list = TagList::new(store, FileSnapshot::new(vec![], "file", "mp4", "file.mp4"));
        for name in ["AC/DC", "v1.2"] {
            let id = list.tag_id_by_name(name).expect(name);
            assert!(!list.toggle_by_id(id), "{name}");
            assert!(!list.get_tag(id).unwrap().is_checked(), "{name}");
            list.set_checked_by_name(name, true);
            assert!(!list.get_tag(id).unwrap().is_checked(), "{name}");
        }
        let pick = list.tag_id_by_name("pick").expect("pick");
        assert!(list.toggle_by_id(pick));
        assert!(list.toggle_by_id(pick), "unchecked again");
    }

    #[test]
    fn unsaved_tags_stay_first_after_save_undo_redo_of_a_new_tag() {
        let mut list = list_with_unsaved_zork();
        let id = list.create_new_tag("Mew").unwrap();
        assert_unsaved_first(&list, "created");

        list.save_tag(id).unwrap();
        assert_unsaved_first(&list, "saved");
        let color_index = list.get_tag(id).unwrap().color_index();

        list.unsave_tag(id).unwrap();
        assert_unsaved_first(&list, "unsaved (undo)");

        list.save_tag_with_color(id, color_index).unwrap();
        assert_unsaved_first(&list, "saved again (redo)");
        assert!(
            !stored_flags(&list)[0],
            "Zork (unsaved) leads, then the stored tags"
        );
    }

    #[test]
    fn an_unsaved_tag_goes_back_ahead_of_the_stored_ones_after_unsave() {
        let mut list = list_with_unsaved_zork();
        let id = list
            .insert_new_tag("Tail", Position::Last)
            .expect("a new tag");
        list.save_tag(id).unwrap();
        assert_unsaved_first(&list, "saved");

        list.unsave_tag(id).unwrap();
        assert_unsaved_first(&list, "unsaved (undo)");
    }

    #[test]
    fn test_tag_creation() {
        let id = Uuid::new_v4();
        let tag = Tag::with_id(TagId(id), "Action", 0, true);
        assert_eq!(tag.id().0, id);
        assert_eq!(tag.tag(), "Action");
        assert_eq!(tag.color_index(), 0);
    }

    #[test]
    fn test_tag_list_reflects_stored_tags() {
        let store = FakeAppStorage::new()
            .add_stored_tag(StoredTag::with_all(Uuid::new_v4(), "A", 1, false), 0)
            .add_stored_tag(StoredTag::with_all(Uuid::new_v4(), "B", 2, false), 1)
            .add_stored_tag(StoredTag::with_all(Uuid::new_v4(), "C", 3, false), 2);
        let list = TagList::new(store, FileSnapshot::default());
        assert_eq!(list.filtered_display_tag_ids().len(), 3);
        assert_eq!(
            list.get_tag(list.filtered_display_tag_ids()[0])
                .unwrap()
                .tag(),
            "A"
        );
        assert_eq!(
            list.get_tag(list.filtered_display_tag_ids()[1])
                .unwrap()
                .tag(),
            "B"
        );
        assert_eq!(
            list.get_tag(list.filtered_display_tag_ids()[2])
                .unwrap()
                .tag(),
            "C"
        );
    }

    #[test]
    fn set_checked_by_name_checks_unchecks_and_adds_a_missing_tag() {
        let store =
            FakeAppStorage::new().add_stored_tag(StoredTag::new(Uuid::new_v4(), "Commented"), 0);
        let mut list = TagList::new(store, FileSnapshot::default());
        list.set_checked_by_name("commented", true);
        assert_eq!(list.file_snapshot().tags(), ["Commented"]);
        list.set_checked_by_name("Commented", true);
        assert_eq!(
            list.file_snapshot().tags(),
            ["Commented"],
            "already checked stays checked"
        );
        list.set_checked_by_name("Commented", false);
        assert!(list.file_snapshot().tags().is_empty());

        list.set_checked_by_name("Noted", false);
        assert!(
            !list.has_tag_with_name("Noted"),
            "unchecking a missing tag adds nothing"
        );
        list.set_checked_by_name("Noted", true);
        assert_eq!(list.file_snapshot().tags(), ["Noted"]);
    }

    /// #841: the folder's tag is "Commented" and the clip is named with "commented": it is
    /// tagged already, so checking adds no second one, and unchecking takes its own off.
    #[test]
    fn a_tag_the_clip_has_in_other_capitals_is_checked_once_and_unchecked() {
        let store =
            FakeAppStorage::new().add_stored_tag(StoredTag::new(Uuid::new_v4(), "Commented"), 0);
        let mut list = TagList::new(store, FileSnapshot::parse("commented.clip.mp4"));
        assert!(list.set_checked_by_name("Commented", true));
        assert_eq!(list.file_snapshot().tags(), ["commented"]);
        assert!(list.set_checked_by_name("Commented", false));
        assert!(list.file_snapshot().tags().is_empty());
    }

    #[test]
    fn a_tag_added_by_name_goes_last() {
        let store = FakeAppStorage::new()
            .add_stored_tag(StoredTag::new(Uuid::new_v4(), "A"), 0)
            .add_stored_tag(StoredTag::new(Uuid::new_v4(), "B"), 1);
        let snapshot = FileSnapshot::new(
            vec!["A".to_string(), "B".to_string()],
            "clip",
            ".mp4",
            "A.B.clip.mp4",
        );
        let mut list = TagList::new(store, snapshot);
        list.set_checked_by_name("Commented", true);
        assert_eq!(list.file_snapshot().tags(), ["A", "B", "Commented"]);
        let last_shown = list
            .filtered_display_tag_ids()
            .last()
            .and_then(|id| list.get_tag(*id))
            .map(|t| t.tag());
        assert_eq!(last_shown, Some("Commented"));
    }

    #[test]
    fn starred_tags_follow_the_search_filter() {
        let store = FakeAppStorage::new()
            .add_stored_tag(StoredTag::with_all(Uuid::new_v4(), "Airplane", 1, true), 0)
            .add_stored_tag(StoredTag::with_all(Uuid::new_v4(), "Boat", 2, true), 1);
        let mut list = TagList::new(store, FileSnapshot::default());
        assert_eq!(list.starred_tags_in_display_order().len(), 2);
        list.set_filter("air");
        let names: Vec<&str> = list
            .starred_tags_in_display_order()
            .iter()
            .map(|t| t.tag())
            .collect();
        assert_eq!(names, ["Airplane"]);
    }

    #[test]
    fn test_tag_list_first_and_last() {
        let store = FakeAppStorage::new()
            .add_stored_tag(StoredTag::with_all(Uuid::new_v4(), "First", 1, false), 0)
            .add_stored_tag(StoredTag::with_all(Uuid::new_v4(), "Last", 2, false), 0);
        let list = TagList::new(store, FileSnapshot::default());
        let ids = list.filtered_display_tag_ids();
        assert_eq!(list.get_tag(ids[0]).unwrap().tag(), "First");
        assert_eq!(list.get_tag(ids[ids.len() - 1]).unwrap().tag(), "Last");
    }

    #[test]
    fn test_tag_list_snapshot_only_tags_first_and_stored_flag() {
        let store = FakeAppStorage::new()
            .add_stored_tag(StoredTag::new(Uuid::new_v4(), "StoredA"), 0)
            .add_stored_tag(StoredTag::new(Uuid::new_v4(), "StoredB"), 0);
        let snapshot = FileSnapshot::new(
            vec!["OnlyInSnapshot".to_string(), "StoredA".to_string()],
            "name",
            "ext",
            "initial",
        );
        let list = TagList::new(store, snapshot);
        assert!(list.filtered_display_tag_ids().len() >= 2);
        let first_id = list.filtered_display_tag_ids()[0];
        let first = list.get_tag(first_id).unwrap();
        assert_eq!(first.tag(), "OnlyInSnapshot");
        assert!(
            first.is_checked(),
            "snapshot-only tags appear in the file name so they init with checked=true"
        );
        assert!(!first.is_stored());
        assert_eq!(first.color_index(), 0);
        assert!(!first.is_stored());
        let stored_tag_id = list
            .filtered_display_tag_ids()
            .iter()
            .find(|id| {
                list.get_tag(**id)
                    .map(|t| t.tag() == "StoredA")
                    .unwrap_or(false)
            })
            .copied()
            .unwrap();
        let stored_tag = list.get_tag(stored_tag_id).unwrap();
        assert!(stored_tag.is_stored());
        assert!(stored_tag.is_checked());
    }

    #[test]
    fn test_filtered_display_tag_ids_case_insensitive_contains() {
        let store = FakeAppStorage::new()
            .add_stored_tag(StoredTag::new(Uuid::new_v4(), "Action"), 0)
            .add_stored_tag(StoredTag::new(Uuid::new_v4(), "Comedy"), 0)
            .add_stored_tag(StoredTag::new(Uuid::new_v4(), "Sci-Fi"), 0)
            .add_stored_tag(StoredTag::new(Uuid::new_v4(), "Documentary"), 0);
        let mut list = TagList::new(store, FileSnapshot::default());
        assert_eq!(list.filtered_display_tag_ids().len(), 4);
        list.set_filter("com");
        assert_eq!(list.filtered_display_tag_ids().len(), 1);
        assert_eq!(
            list.filtered_display_tag_ids()
                .first()
                .and_then(|id| list.get_tag(*id))
                .map(|t| t.tag()),
            Some("Comedy")
        );
        list.set_filter("COM");
        assert_eq!(list.filtered_display_tag_ids().len(), 1);
        list.set_filter("i");
        assert_eq!(list.filtered_display_tag_ids().len(), 2);
        list.set_filter("  ");
        assert_eq!(list.filtered_display_tag_ids().len(), 4);
    }

    #[test]
    fn reorder_checked_to_index_only_affects_file_name_order() {
        let store = FakeAppStorage::new()
            .add_stored_tag(StoredTag::with_all(Uuid::new_v4(), "A", 1, false), 0)
            .add_stored_tag(StoredTag::with_all(Uuid::new_v4(), "B", 2, false), 0)
            .add_stored_tag(StoredTag::with_all(Uuid::new_v4(), "C", 3, false), 0);
        let snapshot =
            FileSnapshot::new(vec!["A".into(), "B".into(), "C".into()], "n", "ext", "init");
        let mut list = TagList::new(store, snapshot);
        assert_eq!(list.file_snapshot().tags(), ["A", "B", "C"]);
        let a_id = list.checked_tag_id_at(0).unwrap();
        let c_id = list.checked_tag_id_at(2).unwrap();
        list.reorder_tag_to_index(c_id, 0);
        assert_eq!(list.file_snapshot().tags(), ["C", "A", "B"]);
        list.reorder_tag_to_index(a_id, 2);
        assert_eq!(list.file_snapshot().tags(), ["C", "B", "A"]);
        assert_eq!(list.filtered_display_tag_ids().len(), 3);
    }

    // --- Init order and invariants (stored → hash; snapshot not in stored → hash; stored not in snapshot → ordered; snapshot reversed deduped → ordered; display = ordered; filter empty ⇒ display = filtered) ---

    #[test]
    fn init_hash_has_all_stored_and_snapshot_no_duplicates() {
        let store = FakeAppStorage::new()
            .add_stored_tag(StoredTag::with_all(Uuid::new_v4(), "StoredA", 1, false), 0)
            .add_stored_tag(StoredTag::with_all(Uuid::new_v4(), "StoredB", 2, false), 0);
        let snapshot = FileSnapshot::new(
            vec!["StoredA".into(), "OnlySnapshot".into()],
            "n",
            "ext",
            "init",
        );
        let list = TagList::new(store, snapshot);
        let ids = list.filtered_display_tag_ids();
        let names: Vec<String> = ids
            .iter()
            .filter_map(|id| list.get_tag(*id))
            .map(|t| t.tag().to_string())
            .collect();
        let unique: std::collections::HashSet<_> = names.iter().collect();
        assert_eq!(unique.len(), ids.len(), "hash has no duplicate values");
        assert!(names.contains(&"StoredA".to_string()));
        assert!(names.contains(&"StoredB".to_string()));
        assert!(names.contains(&"OnlySnapshot".to_string()));
        assert_eq!(ids.len(), 3);
    }

    #[test]
    fn init_snapshot_duplicates_removed_from_ordered() {
        let store = FakeAppStorage::new();
        let snapshot = FileSnapshot::new(
            vec!["A".into(), "B".into(), "A".into(), "C".into()],
            "n",
            "ext",
            "init",
        );
        let list = TagList::new(store, snapshot);
        let ids = list.filtered_display_tag_ids();
        let names: Vec<String> = ids
            .iter()
            .filter_map(|id| list.get_tag(*id))
            .map(|t| t.tag().to_string())
            .collect();
        assert_eq!(names, ["A", "B", "C"], "deduped snapshot order");
    }

    #[test]
    fn init_snapshot_tags_at_beginning_in_snapshot_order() {
        let store = FakeAppStorage::new()
            .add_stored_tag(StoredTag::with_all(Uuid::new_v4(), "Stored1", 10, false), 0)
            .add_stored_tag(StoredTag::with_all(Uuid::new_v4(), "Stored2", 20, false), 0);
        let snapshot = FileSnapshot::new(vec!["SnapX".into(), "SnapY".into()], "n", "ext", "init");
        let list = TagList::new(store, snapshot);
        let ids = list.filtered_display_tag_ids();
        let names: Vec<String> = ids
            .iter()
            .filter_map(|id| list.get_tag(*id))
            .map(|t| t.tag().to_string())
            .collect();
        assert_eq!(names[0], "SnapX");
        assert_eq!(names[1], "SnapY");
        assert!(names[2] == "Stored1" || names[2] == "Stored2");
        assert!(names[3] == "Stored1" || names[3] == "Stored2");
    }

    #[test]
    fn init_stored_empty_ordered_equals_snapshot_order() {
        let store = FakeAppStorage::new();
        let snapshot =
            FileSnapshot::new(vec!["P".into(), "Q".into(), "R".into()], "n", "ext", "init");
        let list = TagList::new(store, snapshot);
        let ids = list.filtered_display_tag_ids();
        let names: Vec<String> = ids
            .iter()
            .filter_map(|id| list.get_tag(*id))
            .map(|t| t.tag().to_string())
            .collect();
        assert_eq!(names, ["P", "Q", "R"]);
    }

    #[test]
    fn init_snapshot_empty_ordered_equals_stored_order() {
        let store = FakeAppStorage::new()
            .add_stored_tag(StoredTag::with_all(Uuid::new_v4(), "A", 1, false), 0)
            .add_stored_tag(StoredTag::with_all(Uuid::new_v4(), "B", 2, false), 0)
            .add_stored_tag(StoredTag::with_all(Uuid::new_v4(), "C", 3, false), 0);
        let list = TagList::new(store, FileSnapshot::default());
        let ids = list.filtered_display_tag_ids();
        assert_eq!(list.get_tag(ids[0]).unwrap().tag(), "A");
        assert_eq!(list.get_tag(ids[1]).unwrap().tag(), "B");
        assert_eq!(list.get_tag(ids[2]).unwrap().tag(), "C");
    }

    #[test]
    fn init_stored_not_in_snapshot_after_snapshot_tags() {
        let store = FakeAppStorage::new()
            .add_stored_tag(StoredTag::with_all(Uuid::new_v4(), "S", 1, false), 0)
            .add_stored_tag(StoredTag::with_all(Uuid::new_v4(), "T", 2, false), 0);
        let snapshot = FileSnapshot::new(vec!["S".into()], "n", "ext", "init");
        let list = TagList::new(store, snapshot);
        let ids = list.filtered_display_tag_ids();
        let names: Vec<String> = ids
            .iter()
            .filter_map(|id| list.get_tag(*id))
            .map(|t| t.tag().to_string())
            .collect();
        assert_eq!(names[0], "S");
        assert_eq!(names[1], "T");
    }

    // --- Search ranking tests ---

    fn make_stored_list(names: &[&str]) -> TagList<FakeAppStorage> {
        let mut store = FakeAppStorage::new();
        for (i, name) in names.iter().enumerate() {
            store = store.add_stored_tag(
                StoredTag::with_all(Uuid::new_v4(), *name, (i + 1) as i64, false),
                0,
            );
        }
        TagList::new(store, FileSnapshot::default())
    }

    fn filtered_names(list: &TagList<FakeAppStorage>) -> Vec<String> {
        list.filtered_display_tag_ids()
            .iter()
            .filter_map(|id| list.get_tag(*id))
            .map(|t| t.tag().to_string())
            .collect()
    }

    #[test]
    fn rank_full_match_first() {
        let mut list = make_stored_list(&["Hello", "aHello", "Hel"]);
        list.set_filter("Hel");
        assert_eq!(filtered_names(&list), ["Hel", "Hello", "aHello"]);
    }

    #[test]
    fn rank_prefix_before_contains() {
        let mut list = make_stored_list(&["Hello", "aHello", "Hel"]);
        list.set_filter("H");
        assert_eq!(filtered_names(&list), ["Hello", "Hel", "aHello"]);
    }

    #[test]
    fn rank_contains_only() {
        let mut list = make_stored_list(&["Hello", "aHello", "Hel"]);
        list.set_filter("l");
        assert_eq!(filtered_names(&list), ["Hello", "aHello", "Hel"]);
    }

    #[test]
    fn rank_case_insensitive() {
        let mut list = make_stored_list(&["Hello", "aHello", "Hel"]);
        list.set_filter("hel");
        assert_eq!(filtered_names(&list), ["Hel", "Hello", "aHello"]);
    }

    #[test]
    fn rank_empty_query_preserves_original_order() {
        let mut list = make_stored_list(&["Hello", "aHello", "Hel"]);
        list.set_filter("");
        assert_eq!(filtered_names(&list), ["Hello", "aHello", "Hel"]);
    }

    #[test]
    fn init_filter_empty_display_order_equals_filtered_order() {
        let store = FakeAppStorage::new()
            .add_stored_tag(StoredTag::with_all(Uuid::new_v4(), "A", 1, false), 0)
            .add_stored_tag(StoredTag::with_all(Uuid::new_v4(), "B", 2, false), 0)
            .add_stored_tag(StoredTag::with_all(Uuid::new_v4(), "C", 3, false), 0);
        let mut list = TagList::new(store, FileSnapshot::default());
        list.set_filter("");
        let filtered = list.filtered_display_tag_ids();
        assert_eq!(filtered.len(), 3);
        let names: Vec<String> = filtered
            .iter()
            .filter_map(|id| list.get_tag(*id))
            .map(|t| t.tag().to_string())
            .collect();
        assert_eq!(
            names,
            ["A", "B", "C"],
            "filtered order = display order when filter empty"
        );
    }

    /// A clip whose name repeats a tag gets one tag of that name, the one on screen (#637).
    #[test]
    fn a_name_that_repeats_a_tag_gives_one_tag() {
        let snapshot = FileSnapshot::parse("rough.rough.clip.mp4");
        assert_eq!(
            snapshot.tags(),
            ["rough", "rough"],
            "the name repeats the tag"
        );
        let list = TagList::new(FakeAppStorage::new(), snapshot);
        let rough: Vec<_> = list
            .tags_by_id
            .values()
            .filter(|t| t.tag() == "rough")
            .collect();
        assert_eq!(rough.len(), 1, "no orphan copy");
        let id = list.tag_id_named_exactly("rough").expect("found");
        assert!(list.display_tag_ids.get(&id).is_some(), "the tag on screen");
        assert_eq!(list.tags_by_id.len(), list.display_tag_ids.iter().count());
    }

    /// With other tags of the same name that are not on screen, the one on screen is found
    /// (#637): the pick does not depend on `tags_by_id`'s order.
    #[test]
    fn the_tag_on_screen_is_the_one_named_exactly() {
        let mut list = TagList::new(FakeAppStorage::new(), FileSnapshot::parse("rough.clip.mp4"));
        let on_screen = list.tag_id_named_exactly("rough").expect("found");
        for _ in 0..50 {
            let id = TagId::new();
            let orphan = Tag::with_id_order_checked(id, "rough", 0, false, 0, true);
            list.tags_by_id.insert(id, orphan);
        }
        assert_eq!(list.tag_id_named_exactly("rough"), Some(on_screen));
    }

    /// Paste (new_unlocked) must produce selected order = snapshot order regardless of DB order.
    #[test]
    fn new_selected_matches_snapshot_order_regardless_of_db_order() {
        // DB stores tags in order C, A, D, B (different from snapshot A, B, C, D).
        let store = FakeAppStorage::new()
            .add_stored_tag(StoredTag::with_all(Uuid::new_v4(), "C", 1, false), 0)
            .add_stored_tag(StoredTag::with_all(Uuid::new_v4(), "A", 2, false), 0)
            .add_stored_tag(StoredTag::with_all(Uuid::new_v4(), "D", 3, false), 0)
            .add_stored_tag(StoredTag::with_all(Uuid::new_v4(), "B", 4, false), 0);
        let snapshot = FileSnapshot::new(
            vec!["A".into(), "B".into(), "C".into(), "D".into()],
            "name",
            "mp4",
            "A.B.C.D.name.mp4",
        );
        let list = TagList::new(store, snapshot);
        // file_snapshot() returns checked tags in selected order — must be A, B, C, D.
        assert_eq!(list.file_snapshot().tags(), ["A", "B", "C", "D"]);
    }

    /// FILE=A B C D F, DB=G A H D C.
    /// Display must keep DB order for stored tags; unsaved B goes after A, unsaved F after D.
    /// Selected must be snapshot order. is_selected_match must be false (D before C in display, C before D in selected).
    #[test]
    fn display_db_order_unsaved_after_predecessor_is_selected_match_false() {
        let store = FakeAppStorage::new()
            .add_stored_tag(StoredTag::with_all(Uuid::new_v4(), "G", 1, false), 0)
            .add_stored_tag(StoredTag::with_all(Uuid::new_v4(), "A", 2, false), 0)
            .add_stored_tag(StoredTag::with_all(Uuid::new_v4(), "H", 3, false), 0)
            .add_stored_tag(StoredTag::with_all(Uuid::new_v4(), "D", 4, false), 0)
            .add_stored_tag(StoredTag::with_all(Uuid::new_v4(), "C", 5, false), 0);
        let snapshot = FileSnapshot::new(
            vec!["A".into(), "B".into(), "C".into(), "D".into(), "F".into()],
            "name",
            "mp4",
            "A.B.C.D.F.name.mp4",
        );
        let list = TagList::new(store, snapshot);

        // Selected (file name panel) must follow snapshot order.
        assert_eq!(list.file_snapshot().tags(), ["A", "B", "C", "D", "F"]);

        // Display must have B after A and F after D (unsaved tags inserted near predecessors).
        let display_names = list.display_tag_names_ordered();
        let b_pos = display_names.iter().position(|n| n == "B").unwrap();
        let a_pos = display_names.iter().position(|n| n == "A").unwrap();
        let f_pos = display_names.iter().position(|n| n == "F").unwrap();
        let d_pos = display_names.iter().position(|n| n == "D").unwrap();
        assert!(
            b_pos == a_pos + 1,
            "B must be immediately after A in display, got display={display_names:?}"
        );
        assert!(
            f_pos == d_pos + 1,
            "F must be immediately after D in display, got display={display_names:?}"
        );

        // Orders differ (D before C in display, C before D in selected) → is_selected_match = false.
        assert!(!list.is_selected_match_display_order());
        assert!(!list.sync_locked());
    }

    #[test]
    fn the_longest_name_and_having_tags_ignore_the_filter() {
        let store = FakeAppStorage::new()
            .add_stored_tag(
                StoredTag::with_all(Uuid::new_v4(), "golden-hour", 1, false),
                0,
            )
            .add_stored_tag(StoredTag::with_all(Uuid::new_v4(), "wide", 2, false), 0);
        let snapshot = FileSnapshot::new(vec![], "name", "mp4", "name.mp4");
        let mut list = TagList::new(store, snapshot);
        list.set_filter("wide");
        let chars = |name: &str| name.chars().count() as f32;
        assert_eq!(list.widest_tag_name(chars), "golden-hour".len() as f32);
        assert!(list.has_tags());
        list.set_filter("nothing like it");
        assert!(list.has_tags());
    }

    use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering::SeqCst};
    use std::sync::Arc;

    /// A store whose order update is refused while `refuse` is set.
    #[derive(Clone)]
    struct NoOrderStore {
        inner: FakeAppStorage,
        refuse: Arc<AtomicBool>,
        orders_saved: Arc<AtomicUsize>,
    }

    type StoreResult<T> = Result<T, Box<dyn std::error::Error + Send + Sync>>;

    impl StoredTagStore for NoOrderStore {
        fn get_stored_tags(&self) -> StoreResult<Vec<StoredTag>> {
            self.inner.get_stored_tags()
        }
        fn get_tag_color_mapping(&self) -> StoreResult<crate::TagColorMapping> {
            self.inner.get_tag_color_mapping()
        }
        fn save_tag(&mut self, tag: StoredTag, color_index: u8) -> StoreResult<()> {
            self.inner.save_tag(tag, color_index)
        }
        fn remove_stored_tag_by_id(&mut self, tag_id: Uuid) -> StoreResult<()> {
            self.inner.remove_stored_tag_by_id(tag_id)
        }
        fn update_tag_orders(&mut self, tag_orders: &[(Uuid, i64)]) -> StoreResult<()> {
            if self.refuse.load(SeqCst) {
                return Err("refused".into());
            }
            self.orders_saved.fetch_add(1, SeqCst);
            self.inner.update_tag_orders(tag_orders)
        }
    }

    /// A list on a real tag file (the built-in tags), and the names in the file's order.
    fn list_on_file(name: &str) -> (TagList<crate::FolderTagStore>, impl Fn() -> Vec<String>) {
        let folder = crate::test_support::fresh_dir(name);
        let store = crate::FolderTagStore::for_folder(&folder);
        let list = TagList::new(store.clone(), FileSnapshot::parse("clip.mp4"));
        let in_file = move || {
            let tags = store.get_stored_tags().expect("tags");
            tags.iter().map(|t| t.value().to_string()).collect()
        };
        (list, in_file)
    }

    fn add_tag(list: &mut TagList<crate::FolderTagStore>, name: &str) {
        assert!(list.create_new_tag(name.to_string()).is_some());
        let id = list.tag_id_by_name(name).expect("new tag");
        list.save_tag(id).expect("save");
    }

    fn delete_tag(list: &mut TagList<crate::FolderTagStore>, name: &str) {
        let id = list.tag_id_by_name(name).expect("tag");
        list.remove_stored_tag_by_id(id).expect("delete");
    }

    /// #730: starring a tag leaves it where it is in the tag file, also after tags were added.
    #[test]
    fn a_star_does_not_move_the_tag_in_the_file() {
        let (mut list, in_file) = list_on_file("order-star");
        for name in ["one", "two", "three"] {
            add_tag(&mut list, name);
        }
        assert_eq!(in_file(), list.display_tag_names_ordered());
        let last = list.display_tag_names_ordered().pop().expect("a tag");
        let id = list.tag_id_by_name(&last).expect("tag");
        list.star_tag(id).expect("star");
        assert_eq!(in_file(), list.display_tag_names_ordered());
    }

    /// #730: a tag added after others were deleted is first in the tag file, as in the list.
    #[test]
    fn a_tag_added_after_deletes_has_its_place_in_the_file() {
        let (mut list, in_file) = list_on_file("order-add");
        for name in ["pick", "skip", "review"] {
            delete_tag(&mut list, name);
        }
        add_tag(&mut list, "one");
        assert_eq!(in_file(), list.display_tag_names_ordered());
        // Undone and redone, as Ctrl+Z and Ctrl+Y do.
        let id = list.tag_id_by_name("one").expect("one");
        delete_tag(&mut list, "one");
        assert!(list.create_tag_with_id(id, "one"));
        list.save_tag_with_color(id, 1).expect("save");
        assert_eq!(in_file(), list.display_tag_names_ordered());
    }

    /// #730: a deleted tag that comes back has its old place in the tag file, as in the list.
    #[test]
    fn a_deleted_tag_comes_back_in_its_place_in_the_file() {
        let (mut list, in_file) = list_on_file("order-restore");
        for name in ["one", "two", "three"] {
            add_tag(&mut list, name);
        }
        let last = list.display_tag_names_ordered().pop().expect("a tag");
        let id = list.tag_id_by_name(&last).expect("tag");
        let (name, color, stored, starred, checked, order, selected) =
            list.capture_delete_data(id).expect("the tag");
        delete_tag(&mut list, &last);
        list.restore_deleted_tag(id, &name, color, stored, starred, checked, order, selected)
            .expect("restore");
        assert_eq!(in_file(), list.display_tag_names_ordered());
    }

    /// #730: a deleted tag brought back after the list was built again (another clip was open)
    /// can share its key with another tag. The file has the order the grid shows all the same.
    #[test]
    fn a_tag_brought_back_in_a_new_list_is_in_the_file_where_the_grid_shows_it() {
        for tag in ["skip", "pick", "wide"] {
            let folder = crate::test_support::fresh_dir(&format!("order-rebuilt-{tag}"));
            let store = crate::FolderTagStore::for_folder(&folder);
            let mut list = TagList::new(store.clone(), FileSnapshot::parse("clip.mp4"));
            let id = list.tag_id_by_name(tag).expect("a built-in tag");
            let (name, color, stored, starred, checked, order, selected) =
                list.capture_delete_data(id).expect("the tag");
            delete_tag(&mut list, tag);
            let mut list = TagList::new(store.clone(), FileSnapshot::parse("clip.mp4"));
            list.restore_deleted_tag(id, &name, color, stored, starred, checked, order, selected)
                .expect("restore");
            let rebuilt = TagList::new(store, FileSnapshot::parse("clip.mp4"));
            assert_eq!(
                rebuilt.display_tag_names_ordered(),
                list.display_tag_names_ordered(),
                "{tag}"
            );
        }
    }

    /// #730: a star keeps an order made in the file itself since the clip was opened.
    #[test]
    fn a_star_keeps_an_order_made_in_the_file() {
        let (mut list, in_file) = list_on_file("order-by-hand");
        let mut other = TagList::new(
            list.store.clone(),
            FileSnapshot::parse("skip.pick.clip.mp4"),
        );
        other
            .sync_selected_to_display()
            .expect("another window's order");
        let ordered = in_file();
        assert_ne!(ordered, list.display_tag_names_ordered(), "setup");
        let id = list.tag_id_by_name("timelapse").expect("tag");
        list.star_tag(id).expect("star");
        assert_eq!(in_file(), ordered);
    }

    /// #730: a tag this list does not know (another window added it) stays on its line when a
    /// tag is starred or added here.
    #[test]
    fn a_tag_from_elsewhere_stays_on_its_line() {
        let (mut list, in_file) = list_on_file("order-foreign");
        for name in ["pick", "skip", "review"] {
            delete_tag(&mut list, name);
        }
        let mut store = list.store.clone();
        let foreign = StoredTag::with_all(Uuid::new_v4(), "foreign", i64::MAX, false);
        store.save_tag(foreign, 1).expect("another window's tag");
        for name in ["wide", "timelapse"] {
            let id = list.tag_id_by_name(name).expect("tag");
            list.star_tag(id).expect("star");
        }
        add_tag(&mut list, "one");
        let names = in_file();
        assert_eq!(
            names.last().map(String::as_str),
            Some("foreign"),
            "{names:?}"
        );
        assert_eq!(names[..names.len() - 1], list.display_tag_names_ordered());
    }

    /// #728: a tag that was written is saved, also when the other tags' order right after is
    /// refused; the next save writes that order.
    #[test]
    fn a_refused_order_update_is_tried_again_with_the_next_save() {
        let store = NoOrderStore {
            inner: FakeAppStorage::new(),
            refuse: Arc::new(AtomicBool::new(true)),
            orders_saved: Arc::default(),
        };
        let (refuse, orders_saved) = (store.refuse.clone(), store.orders_saved.clone());
        let mut list = TagList::new(store, FileSnapshot::parse("a.b.clip.mp4"));
        let a = list.tag_id_by_name("a").expect("a");
        let b = list.tag_id_by_name("b").expect("b");
        list.save_tag(a).expect("the tag itself is written");
        assert!(list.get_tag(a).is_some_and(|t| t.is_stored()));
        assert_eq!(orders_saved.load(SeqCst), 0);

        refuse.store(false, SeqCst);
        list.save_tag(b).expect("save");
        assert_eq!(orders_saved.load(SeqCst), 1, "the order is written now");
        assert!(!list.display_order_unsaved, "nothing is left to save");
    }
}
