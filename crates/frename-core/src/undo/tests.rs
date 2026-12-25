#![allow(clippy::module_inception)]
/// Unit tests for the undo system (derived from UNDO_TESTS.md).
///
/// These tests cover History management and ReorderTagCommand.
/// NavigateFileCommand is tested in integration (would require real fs rename).
#[cfg(test)]
mod tests {
    use std::path::PathBuf;
    use std::time::SystemTime;

    use crate::db::fake_app_storage::FakeAppStorage;
    use crate::db::StoredTagStore;
    use crate::undo::{
        AddMarkerCommand, CheckTagsCommand, CreateTagCommand, DeleteMarkerCommand,
        DeleteTagCommand, History, NavigateFileCommand, PasteTagsCommand, RenameFileCommand,
        ReorderTagCommand, SaveTagCommand, SetCommentCommand, SetMarkerColorCommand,
        SetMarkerNameCommand, SetMarkerSpanCommand, SetMarkerTextCommand, SetSegmentCommand,
        StarTagCommand, SyncTagOrderCommand, ToggleTagCommand, UndoContext,
    };
    use crate::{
        Directory, File, FileId, FileSnapshot, FolderTagStore, Marker, MarkerColor, StoredTag,
        TagList,
    };
    use uuid::Uuid;

    // --- helpers ---

    fn make_store_with_tags(names: &[&str]) -> FakeAppStorage {
        names
            .iter()
            .enumerate()
            .fold(FakeAppStorage::new(), |store, (i, name)| {
                store.add_stored_tag(
                    StoredTag::with_all(Uuid::new_v4(), *name, (i + 1) as i64, false),
                    0,
                )
            })
    }

    fn snapshot_with_tags(names: &[&str]) -> FileSnapshot {
        FileSnapshot::new(
            names.iter().map(|s| s.to_string()).collect(),
            "file",
            "mp4",
            "file.mp4",
        )
    }

    fn empty_directory() -> Directory<FakeAppStorage> {
        Directory::with_files(PathBuf::from("C:/test"), vec![], FakeAppStorage::new())
    }

    // --- History management ---

    #[test]
    fn history_empty_at_startup() {
        let history = History::<FakeAppStorage, FakeAppStorage>::new(50);
        assert!(!history.can_undo());
        assert!(!history.can_redo());
    }

    #[test]
    fn can_undo_redo_update_through_cycle() {
        let store = make_store_with_tags(&["A", "B"]);
        let snapshot = snapshot_with_tags(&["A", "B"]);
        let mut tag_list = TagList::new(store, snapshot);
        let mut dir = empty_directory();
        let mut history = History::new(50);

        let id_a = tag_list.checked_tag_id_at(0).unwrap();
        let fi = tag_list.checked_index_of(id_a).unwrap();
        tag_list.reorder_tag_to_index(id_a, 1);
        history.push(Box::new(ReorderTagCommand {
            moved_id: id_a,
            name: String::new(),
            from_index: fi,
            to_index: 1,
        }));

        assert!(history.can_undo());
        assert!(!history.can_redo());

        let mut ctx = UndoContext {
            directory: &mut dir,
            tag_list: &mut tag_list,
        };
        history.undo(&mut ctx).unwrap();
        assert!(!history.can_undo());
        assert!(history.can_redo());

        let mut ctx = UndoContext {
            directory: &mut dir,
            tag_list: &mut tag_list,
        };
        history.redo(&mut ctx).unwrap();
        assert!(history.can_undo());
        assert!(!history.can_redo());
    }

    #[test]
    fn push_after_undo_clears_redo_stack() {
        let store = make_store_with_tags(&["A", "B", "C"]);
        let snapshot = snapshot_with_tags(&["A", "B", "C"]);
        let mut tag_list = TagList::new(store, snapshot);
        let mut dir = empty_directory();
        let mut history = History::new(50);

        // Two pushes
        let id_a = tag_list.checked_tag_id_at(0).unwrap();
        let id_b = tag_list.checked_tag_id_at(1).unwrap();

        tag_list.reorder_tag_to_index(id_a, 2);
        history.push(Box::new(ReorderTagCommand {
            moved_id: id_a,
            name: String::new(),
            from_index: 0,
            to_index: 2,
        }));
        tag_list.reorder_tag_to_index(id_b, 1);
        history.push(Box::new(ReorderTagCommand {
            moved_id: id_b,
            name: String::new(),
            from_index: 0,
            to_index: 1,
        }));

        // Undo one → redo stack has 1
        {
            let mut ctx = UndoContext {
                directory: &mut dir,
                tag_list: &mut tag_list,
            };
            history.undo(&mut ctx).unwrap();
        }
        assert!(history.can_redo());

        // Push new action → redo stack cleared
        history.push(Box::new(ReorderTagCommand {
            moved_id: id_a,
            name: String::new(),
            from_index: 0,
            to_index: 1,
        }));
        assert!(!history.can_redo());
        assert!(history.can_undo());
    }

    #[test]
    fn history_respects_max_depth() {
        let store = make_store_with_tags(&["A", "B"]);
        let snapshot = snapshot_with_tags(&["A", "B"]);
        let mut tag_list = TagList::new(store, snapshot);
        let mut dir = empty_directory();
        let mut history = History::new(3);

        let id_a = tag_list.checked_tag_id_at(0).unwrap();

        // Push 3 commands (fills max)
        for _ in 0..3 {
            history.push(Box::new(ReorderTagCommand {
                moved_id: id_a,
                name: String::new(),
                from_index: 0,
                to_index: 0,
            }));
        }
        // Push one more — should drop the oldest
        history.push(Box::new(ReorderTagCommand {
            moved_id: id_a,
            name: String::new(),
            from_index: 0,
            to_index: 0,
        }));

        // Still exactly max_depth entries: undo 3 times and then can_undo should be false
        let mut count = 0;
        while history.can_undo() {
            let mut ctx = UndoContext {
                directory: &mut dir,
                tag_list: &mut tag_list,
            };
            history.undo(&mut ctx).unwrap();
            count += 1;
        }
        assert_eq!(count, 3);
    }

    #[test]
    fn undo_with_empty_stack_is_noop() {
        let store = FakeAppStorage::new();
        let mut tag_list = TagList::new(store, FileSnapshot::default());
        let mut dir = empty_directory();
        let mut history = History::<FakeAppStorage, FakeAppStorage>::new(50);

        let mut ctx = UndoContext {
            directory: &mut dir,
            tag_list: &mut tag_list,
        };
        assert!(history.undo(&mut ctx).is_ok());
        assert!(!history.can_undo());
        assert!(!history.can_redo());
    }

    #[test]
    fn redo_with_empty_stack_is_noop() {
        let store = FakeAppStorage::new();
        let mut tag_list = TagList::new(store, FileSnapshot::default());
        let mut dir = empty_directory();
        let mut history = History::<FakeAppStorage, FakeAppStorage>::new(50);

        let mut ctx = UndoContext {
            directory: &mut dir,
            tag_list: &mut tag_list,
        };
        assert!(history.redo(&mut ctx).is_ok());
    }

    // --- ReorderTagCommand ---

    #[test]
    fn undo_reorder_tag_restores_original_order() {
        let store = make_store_with_tags(&["Action", "Comedy", "Summer"]);
        let snapshot = snapshot_with_tags(&["Action", "Comedy", "Summer"]);
        let mut tag_list = TagList::new(store, snapshot);

        let id_action = tag_list.checked_tag_id_at(0).unwrap();
        let fi = tag_list.checked_index_of(id_action).unwrap();
        assert_eq!(fi, 0);

        tag_list.reorder_tag_to_index(id_action, 2);
        assert_eq!(
            tag_list.file_snapshot().tags(),
            ["Comedy", "Summer", "Action"]
        );

        let mut history = History::new(50);
        history.push(Box::new(ReorderTagCommand {
            moved_id: id_action,
            name: String::new(),
            from_index: 0,
            to_index: 2,
        }));

        let mut dir = empty_directory();
        {
            let mut ctx = UndoContext {
                directory: &mut dir,
                tag_list: &mut tag_list,
            };
            history.undo(&mut ctx).unwrap();
        }
        assert_eq!(
            tag_list.file_snapshot().tags(),
            ["Action", "Comedy", "Summer"]
        );
        assert!(!history.can_undo());
        assert!(history.can_redo());
    }

    #[test]
    fn redo_reorder_tag_reapplies_move() {
        let store = make_store_with_tags(&["Action", "Comedy", "Summer"]);
        let snapshot = snapshot_with_tags(&["Action", "Comedy", "Summer"]);
        let mut tag_list = TagList::new(store, snapshot);

        let id_action = tag_list.checked_tag_id_at(0).unwrap();
        tag_list.reorder_tag_to_index(id_action, 2);

        let mut history = History::new(50);
        history.push(Box::new(ReorderTagCommand {
            moved_id: id_action,
            name: String::new(),
            from_index: 0,
            to_index: 2,
        }));

        let mut dir = empty_directory();
        {
            let mut ctx = UndoContext {
                directory: &mut dir,
                tag_list: &mut tag_list,
            };
            history.undo(&mut ctx).unwrap();
        }
        assert_eq!(
            tag_list.file_snapshot().tags(),
            ["Action", "Comedy", "Summer"]
        );

        {
            let mut ctx = UndoContext {
                directory: &mut dir,
                tag_list: &mut tag_list,
            };
            history.redo(&mut ctx).unwrap();
        }
        assert_eq!(
            tag_list.file_snapshot().tags(),
            ["Comedy", "Summer", "Action"]
        );
        assert!(history.can_undo());
        assert!(!history.can_redo());
    }

    #[test]
    fn undo_backward_reorder_restores_order() {
        let store = make_store_with_tags(&["Action", "Comedy", "Summer"]);
        let snapshot = snapshot_with_tags(&["Action", "Comedy", "Summer"]);
        let mut tag_list = TagList::new(store, snapshot);

        let id_summer = tag_list.checked_tag_id_at(2).unwrap();
        tag_list.reorder_tag_to_index(id_summer, 0);
        assert_eq!(
            tag_list.file_snapshot().tags(),
            ["Summer", "Action", "Comedy"]
        );

        let mut history = History::new(50);
        history.push(Box::new(ReorderTagCommand {
            moved_id: id_summer,
            name: String::new(),
            from_index: 2,
            to_index: 0,
        }));

        let mut dir = empty_directory();
        let mut ctx = UndoContext {
            directory: &mut dir,
            tag_list: &mut tag_list,
        };
        history.undo(&mut ctx).unwrap();
        assert_eq!(
            tag_list.file_snapshot().tags(),
            ["Action", "Comedy", "Summer"]
        );
    }

    #[test]
    fn multiple_reorders_unwind_in_sequence() {
        let store = make_store_with_tags(&["Action", "Comedy", "Summer"]);
        let snapshot = snapshot_with_tags(&["Action", "Comedy", "Summer"]);
        let mut tag_list = TagList::new(store, snapshot);
        let mut dir = empty_directory();
        let mut history = History::new(50);

        let id_action = tag_list.checked_tag_id_at(0).unwrap();
        let id_summer = tag_list.checked_tag_id_at(2).unwrap(); // before first reorder

        // Move Action 0→2: Comedy, Summer, Action
        tag_list.reorder_tag_to_index(id_action, 2);
        history.push(Box::new(ReorderTagCommand {
            moved_id: id_action,
            name: String::new(),
            from_index: 0,
            to_index: 2,
        }));

        // In new order: Comedy(0), Summer(1), Action(2). Move Summer (now at 1) to 0: Summer, Comedy, Action
        // We need the new id_summer position
        let id_summer_new = tag_list.checked_tag_id_at(1).unwrap();
        assert_eq!(id_summer_new, id_summer);
        tag_list.reorder_tag_to_index(id_summer, 0);
        history.push(Box::new(ReorderTagCommand {
            moved_id: id_summer,
            name: String::new(),
            from_index: 1,
            to_index: 0,
        }));

        assert_eq!(
            tag_list.file_snapshot().tags(),
            ["Summer", "Comedy", "Action"]
        );

        // Undo second: back to Comedy, Summer, Action
        {
            let mut ctx = UndoContext {
                directory: &mut dir,
                tag_list: &mut tag_list,
            };
            history.undo(&mut ctx).unwrap();
        }
        assert_eq!(
            tag_list.file_snapshot().tags(),
            ["Comedy", "Summer", "Action"]
        );

        // Undo first: back to Action, Comedy, Summer
        {
            let mut ctx = UndoContext {
                directory: &mut dir,
                tag_list: &mut tag_list,
            };
            history.undo(&mut ctx).unwrap();
        }
        assert_eq!(
            tag_list.file_snapshot().tags(),
            ["Action", "Comedy", "Summer"]
        );
        assert!(!history.can_undo());
        assert!(history.can_redo());
    }

    #[test]
    fn undo_reorder_fails_when_tag_deleted() {
        let store = make_store_with_tags(&["Action", "Comedy"]);
        let snapshot = snapshot_with_tags(&["Action", "Comedy"]);
        let mut tag_list = TagList::new(store, snapshot);

        let id_action = tag_list.checked_tag_id_at(0).unwrap();
        tag_list.reorder_tag_to_index(id_action, 1);

        let mut history = History::new(50);
        history.push(Box::new(ReorderTagCommand {
            moved_id: id_action,
            name: String::new(),
            from_index: 0,
            to_index: 1,
        }));

        // Delete the tag from the list (simulate external deletion)
        tag_list.remove_stored_tag_by_id(id_action).unwrap();

        let mut dir = empty_directory();
        let mut ctx = UndoContext {
            directory: &mut dir,
            tag_list: &mut tag_list,
        };
        let result = history.undo(&mut ctx);
        assert!(result.is_err());
        // Stack unchanged — still can_undo
        assert!(history.can_undo());
        assert!(!history.can_redo());
    }

    // --- NavigateFileCommand (pure logic, no real fs rename) ---

    #[test]
    fn navigate_command_undo_restores_selection() {
        let dir_path = PathBuf::from("C:/test");
        let files = vec![
            File::from_path(dir_path.join("a.mp4"), SystemTime::UNIX_EPOCH),
            File::from_path(dir_path.join("b.mp4"), SystemTime::UNIX_EPOCH),
        ];
        let file_a_id = files[0].id();
        let file_b_id = files[1].id();
        let mut directory = Directory::with_files(&dir_path, files, FakeAppStorage::new());
        directory.select_index(1); // start at index 1

        let store = FakeAppStorage::new();
        let mut tag_list = TagList::new(store, FileSnapshot::default());

        let snap_before = FileSnapshot::new(vec![], "a", "mp4", "a.mp4");
        let snap_after = snap_before.clone();

        let mut history = History::new(50);
        history.push(Box::new(NavigateFileCommand {
            file_id: file_a_id,
            to_file_id: file_b_id,
            path_before: dir_path.join("a.mp4"),
            path_after: dir_path.join("a.mp4"), // same path (no rename)
            snapshot_before: snap_before.clone(),
            snapshot_after: snap_after.clone(),
        }));

        {
            let mut ctx = UndoContext {
                directory: &mut directory,
                tag_list: &mut tag_list,
            };
            history.undo(&mut ctx).unwrap();
        }
        assert_eq!(directory.selected_index(), Some(0));
    }

    /// #611: the undo of a move that renamed the clip leaves its edits unsaved. A move that
    /// renamed nothing leaves nothing unsaved, unless the file does not have the edits it gives
    /// back: its save, or a later one, was refused or could not write a comment (#742).
    #[test]
    fn an_undone_move_says_when_its_edits_are_not_on_disk() {
        let dir_path = PathBuf::from("C:/test");
        let leaves = |path_after: &str, listed: &str, comment: &str| {
            let file = File::from_path(dir_path.join(listed), SystemTime::UNIX_EPOCH);
            let id = file.id();
            let directory = Directory::with_files(&dir_path, vec![file], FakeAppStorage::new());
            let mut edits = FileSnapshot::parse(path_after);
            edits.set_comment(comment.to_string());
            // Saved in the video, an In at 0 s reads back as none (#448).
            edits.set_segment_start(Some(0.0));
            let mut history: History<FakeAppStorage, FakeAppStorage> = History::new(50);
            assert_eq!(history.undo_leaves_unsaved(&directory), None, "empty");
            history.push(Box::new(NavigateFileCommand {
                file_id: id,
                to_file_id: FileId::new(),
                path_before: dir_path.join("a.mp4"),
                path_after: dir_path.join(path_after),
                snapshot_before: edits.clone(),
                snapshot_after: edits,
            }));
            history.undo_leaves_unsaved(&directory) == Some(id)
        };
        assert!(leaves("pick.a.mp4", "pick.a.mp4", ""), "renamed back");
        assert!(!leaves("a.mp4", "a.mp4", ""), "nothing to save");
        assert!(leaves("a.mp4", "pick.a.mp4", ""), "the tag is still there");
        assert!(leaves("a.mp4", "a.mp4", "h"), "the comment was not written");
    }

    #[test]
    fn navigate_command_redo_re_applies_selection() {
        let dir_path = PathBuf::from("C:/test");
        let files = vec![
            File::from_path(dir_path.join("a.mp4"), SystemTime::UNIX_EPOCH),
            File::from_path(dir_path.join("b.mp4"), SystemTime::UNIX_EPOCH),
        ];
        let file_a_id = files[0].id();
        let file_b_id = files[1].id();
        let mut directory = Directory::with_files(&dir_path, files, FakeAppStorage::new());
        directory.select_index(1);

        let store = FakeAppStorage::new();
        let mut tag_list = TagList::new(store, FileSnapshot::default());

        let mut history = History::new(50);
        history.push(Box::new(NavigateFileCommand {
            file_id: file_a_id,
            to_file_id: file_b_id,
            path_before: dir_path.join("a.mp4"),
            path_after: dir_path.join("a.mp4"),
            snapshot_before: FileSnapshot::new(vec![], "a", "mp4", "a.mp4"),
            snapshot_after: FileSnapshot::new(vec![], "a", "mp4", "a.mp4"),
        }));

        {
            let mut ctx = UndoContext {
                directory: &mut directory,
                tag_list: &mut tag_list,
            };
            history.undo(&mut ctx).unwrap();
        }
        assert_eq!(directory.selected_index(), Some(0));

        {
            let mut ctx = UndoContext {
                directory: &mut directory,
                tag_list: &mut tag_list,
            };
            history.redo(&mut ctx).unwrap();
        }
        assert_eq!(directory.selected_index(), Some(1));
    }

    // --- CheckTagsCommand ---

    #[test]
    fn checking_several_tags_is_one_step() {
        let store = make_store_with_tags(&["Action", "Beach", "Night"]);
        let snapshot = snapshot_with_tags(&["Action"]);
        let mut tag_list = TagList::new(store, snapshot);
        let mut dir = empty_directory();
        let beach = tag_list.tag_id_by_name("beach").unwrap();
        let night = tag_list.tag_id_by_name("Night").unwrap();
        tag_list.toggle_by_id(beach);
        tag_list.toggle_by_id(night);
        let mut history = History::new(50);
        history.push(Box::new(CheckTagsCommand {
            tag_ids: vec![beach, night],
        }));
        let checked = |list: &TagList<FakeAppStorage>| {
            ["Action", "Beach", "Night"].map(|name| {
                list.get_tag(list.tag_id_by_name(name).unwrap())
                    .unwrap()
                    .is_checked()
            })
        };
        {
            let mut ctx = UndoContext {
                directory: &mut dir,
                tag_list: &mut tag_list,
            };
            history.undo(&mut ctx).unwrap();
        }
        assert_eq!(
            checked(&tag_list),
            [true, false, false],
            "one undo, both off"
        );
        {
            let mut ctx = UndoContext {
                directory: &mut dir,
                tag_list: &mut tag_list,
            };
            history.redo(&mut ctx).unwrap();
        }
        assert_eq!(checked(&tag_list), [true, true, true]);
    }

    #[test]
    fn the_folders_own_tags_are_the_saved_ones() {
        let store = make_store_with_tags(&["Action", "Beach"]);
        let snapshot = snapshot_with_tags(&["Action", "only-in-the-name"]);
        let tag_list = TagList::new(store, snapshot);
        let mut names = tag_list.saved_tag_names();
        names.sort();
        assert_eq!(names, ["Action", "Beach"]);
        assert!(tag_list.tag_id_by_name("ONLY-IN-THE-NAME").is_some());
        assert!(tag_list.tag_id_by_name("missing").is_none());
    }

    /// A step put back at its mark goes under the steps pushed after the mark: undone after
    /// them, redone before them.
    #[test]
    fn a_step_pushed_at_its_mark_goes_under_the_steps_pushed_since() {
        let store = make_store_with_tags(&["A", "B"]);
        let snapshot = snapshot_with_tags(&["A", "B"]);
        let mut tag_list = TagList::new(store, snapshot);
        let mut dir = empty_directory();
        let id_a = tag_list.checked_tag_id_at(0).unwrap();
        let id_b = tag_list.checked_tag_id_at(1).unwrap();
        let checked = |list: &TagList<FakeAppStorage>, id| list.get_tag(id).unwrap().is_checked();

        let mut history = History::new(50);
        let mark = history.mark();
        // B is unchecked after the mark and pushed at once; A's uncheck was made first but is
        // only recorded now, at its mark.
        tag_list.toggle_by_id(id_a);
        tag_list.toggle_by_id(id_b);
        history.push(Box::new(ToggleTagCommand {
            tag_id: id_b,
            was_checked: true,
            unsaved: None,
        }));
        history.push_at_mark(
            mark,
            Box::new(ToggleTagCommand {
                tag_id: id_a,
                was_checked: true,
                unsaved: None,
            }),
        );

        let mut step = |history: &mut History<_, _>, undo: bool, list: &mut TagList<_>| {
            let mut ctx = UndoContext {
                directory: &mut dir,
                tag_list: list,
            };
            if undo {
                history.undo(&mut ctx).unwrap();
            } else {
                history.redo(&mut ctx).unwrap();
            }
        };
        step(&mut history, true, &mut tag_list);
        assert!(
            checked(&tag_list, id_b) && !checked(&tag_list, id_a),
            "B first"
        );
        step(&mut history, true, &mut tag_list);
        assert!(checked(&tag_list, id_a), "then A");
        assert!(!history.can_undo());
        step(&mut history, false, &mut tag_list);
        assert!(
            !checked(&tag_list, id_a) && checked(&tag_list, id_b),
            "redo: A first"
        );
        step(&mut history, false, &mut tag_list);
        assert!(!checked(&tag_list, id_b));
    }

    /// `clear` empties the stacks but keeps counting: a mark taken before it still puts its
    /// step under the steps pushed after the clear.
    #[test]
    fn a_mark_taken_before_a_clear_still_counts_the_steps_after_it() {
        let store = make_store_with_tags(&["A", "B"]);
        let snapshot = snapshot_with_tags(&["A", "B"]);
        let mut tag_list = TagList::new(store, snapshot);
        let mut dir = empty_directory();
        let id_a = tag_list.checked_tag_id_at(0).unwrap();
        let id_b = tag_list.checked_tag_id_at(1).unwrap();
        let toggle = |id| {
            Box::new(ToggleTagCommand {
                tag_id: id,
                was_checked: true,
                unsaved: None,
            })
        };

        let mut history = History::new(50);
        for _ in 0..3 {
            history.push(toggle(id_a));
        }
        let mark = history.mark();
        history.clear();
        assert!(!history.can_undo() && !history.can_redo());
        tag_list.toggle_by_id(id_a);
        tag_list.toggle_by_id(id_b);
        history.push(toggle(id_b));
        history.push_at_mark(mark, toggle(id_a));

        let mut ctx = UndoContext {
            directory: &mut dir,
            tag_list: &mut tag_list,
        };
        history.undo(&mut ctx).unwrap();
        assert!(
            ctx.tag_list.get_tag(id_b).unwrap().is_checked(),
            "B, pushed last, first"
        );
        assert!(!ctx.tag_list.get_tag(id_a).unwrap().is_checked());
    }

    // --- ToggleTagCommand ---

    #[test]
    fn undo_toggle_tag_restores_unchecked() {
        let store = make_store_with_tags(&["Action"]);
        let snapshot = snapshot_with_tags(&["Action"]); // Action is checked
        let mut tag_list = TagList::new(store, snapshot);
        let mut dir = empty_directory();

        let id = tag_list.checked_tag_id_at(0).unwrap();
        let was_checked = true; // it was checked before toggle
        tag_list.toggle_by_id(id); // now unchecked

        let mut history = History::new(50);
        history.push(Box::new(ToggleTagCommand {
            tag_id: id,
            was_checked,
            unsaved: None,
        }));

        {
            let mut ctx = UndoContext {
                directory: &mut dir,
                tag_list: &mut tag_list,
            };
            history.undo(&mut ctx).unwrap();
        }
        // Should be checked again
        assert!(tag_list.get_tag(id).unwrap().is_checked());
    }

    #[test]
    fn redo_toggle_tag_reapplies_uncheck() {
        let store = make_store_with_tags(&["Action"]);
        let snapshot = snapshot_with_tags(&["Action"]);
        let mut tag_list = TagList::new(store, snapshot);
        let mut dir = empty_directory();

        let id = tag_list.checked_tag_id_at(0).unwrap();
        tag_list.toggle_by_id(id); // now unchecked

        let mut history = History::new(50);
        history.push(Box::new(ToggleTagCommand {
            tag_id: id,
            was_checked: true,
            unsaved: None,
        }));

        {
            let mut ctx = UndoContext {
                directory: &mut dir,
                tag_list: &mut tag_list,
            };
            history.undo(&mut ctx).unwrap();
        }
        assert!(tag_list.get_tag(id).unwrap().is_checked());

        {
            let mut ctx = UndoContext {
                directory: &mut dir,
                tag_list: &mut tag_list,
            };
            history.redo(&mut ctx).unwrap();
        }
        assert!(!tag_list.get_tag(id).unwrap().is_checked());
    }

    // --- PasteTagsCommand ---

    #[test]
    fn undo_paste_tags_restores_before_snapshot() {
        let store = make_store_with_tags(&["Action", "Comedy"]);
        let snap_before = snapshot_with_tags(&["Action"]);
        let snap_after = snapshot_with_tags(&["Action", "Comedy"]);
        let mut tag_list = TagList::new(store, snap_after.clone());
        let mut dir = empty_directory();

        let mut history = History::new(50);
        history.push(Box::new(PasteTagsCommand {
            snapshot_before: snap_before.clone(),
            snapshot_after: snap_after.clone(),
        }));

        {
            let mut ctx = UndoContext {
                directory: &mut dir,
                tag_list: &mut tag_list,
            };
            history.undo(&mut ctx).unwrap();
        }
        assert_eq!(tag_list.file_snapshot().tags(), ["Action"]);
    }

    #[test]
    fn redo_paste_tags_reapplies_after_snapshot() {
        let store = make_store_with_tags(&["Action", "Comedy"]);
        let snap_before = snapshot_with_tags(&["Action"]);
        let snap_after = snapshot_with_tags(&["Action", "Comedy"]);
        let mut tag_list = TagList::new(store, snap_after.clone());
        let mut dir = empty_directory();

        let mut history = History::new(50);
        history.push(Box::new(PasteTagsCommand {
            snapshot_before: snap_before.clone(),
            snapshot_after: snap_after.clone(),
        }));

        {
            let mut ctx = UndoContext {
                directory: &mut dir,
                tag_list: &mut tag_list,
            };
            history.undo(&mut ctx).unwrap();
        }
        assert_eq!(tag_list.file_snapshot().tags(), ["Action"]);

        {
            let mut ctx = UndoContext {
                directory: &mut dir,
                tag_list: &mut tag_list,
            };
            history.redo(&mut ctx).unwrap();
        }
        assert_eq!(tag_list.file_snapshot().tags(), ["Action", "Comedy"]);
    }

    // --- DeleteTagCommand ---

    #[test]
    fn undo_delete_tag_restores_tag() {
        let store = make_store_with_tags(&["Action", "Comedy"]);
        let snapshot = snapshot_with_tags(&["Action"]);
        let mut tag_list = TagList::new(store, snapshot);
        let mut dir = empty_directory();

        let id = tag_list.checked_tag_id_at(0).unwrap();
        // Capture before deleting
        let (name, color_index, was_stored, was_starred, was_checked, sort_order, selected_order) =
            tag_list.capture_delete_data(id).unwrap();
        tag_list.remove_stored_tag_by_id(id).unwrap();
        assert!(tag_list.get_tag(id).is_none());

        let mut history = History::new(50);
        history.push(Box::new(DeleteTagCommand {
            tag_id: id,
            tag_name: name,
            color_index,
            was_stored,
            was_starred,
            was_checked,
            sort_order,
            selected_order,
        }));

        {
            let mut ctx = UndoContext {
                directory: &mut dir,
                tag_list: &mut tag_list,
            };
            history.undo(&mut ctx).unwrap();
        }
        assert!(tag_list.get_tag(id).is_some());
    }

    #[test]
    fn undo_delete_tag_restores_the_place_in_the_file_name() {
        // Grid order C, A, B; the file name reads A.C.
        let store = make_store_with_tags(&["C", "A", "B"]);
        let snapshot = snapshot_with_tags(&["A", "C"]);
        let mut tag_list = TagList::new(store, snapshot);
        let mut dir = empty_directory();
        let names = |t: &TagList<FakeAppStorage>| t.file_snapshot().tags().to_vec();
        assert_eq!(names(&tag_list), ["A", "C"]);

        let id = tag_list.checked_tag_id_at(1).unwrap();
        let (name, color_index, was_stored, was_starred, was_checked, sort_order, selected_order) =
            tag_list.capture_delete_data(id).unwrap();
        tag_list.remove_stored_tag_by_id(id).unwrap();
        assert_eq!(names(&tag_list), ["A"]);

        let mut history = History::new(50);
        history.push(Box::new(DeleteTagCommand {
            tag_id: id,
            tag_name: name,
            color_index,
            was_stored,
            was_starred,
            was_checked,
            sort_order,
            selected_order,
        }));
        let mut ctx = UndoContext {
            directory: &mut dir,
            tag_list: &mut tag_list,
        };
        history.undo(&mut ctx).unwrap();
        assert_eq!(names(&tag_list), ["A", "C"]);
    }

    #[test]
    fn redo_delete_tag_removes_tag_again() {
        let store = make_store_with_tags(&["Action"]);
        let snapshot = snapshot_with_tags(&["Action"]);
        let mut tag_list = TagList::new(store, snapshot);
        let mut dir = empty_directory();

        let id = tag_list.checked_tag_id_at(0).unwrap();
        let (name, color_index, was_stored, was_starred, was_checked, sort_order, selected_order) =
            tag_list.capture_delete_data(id).unwrap();
        tag_list.remove_stored_tag_by_id(id).unwrap();

        let mut history = History::new(50);
        history.push(Box::new(DeleteTagCommand {
            tag_id: id,
            tag_name: name,
            color_index,
            was_stored,
            was_starred,
            was_checked,
            sort_order,
            selected_order,
        }));

        {
            let mut ctx = UndoContext {
                directory: &mut dir,
                tag_list: &mut tag_list,
            };
            history.undo(&mut ctx).unwrap();
        }
        assert!(tag_list.get_tag(id).is_some());

        {
            let mut ctx = UndoContext {
                directory: &mut dir,
                tag_list: &mut tag_list,
            };
            history.redo(&mut ctx).unwrap();
        }
        assert!(tag_list.get_tag(id).is_none());
    }

    // --- CreateTagCommand ---

    #[test]
    fn undo_create_tag_removes_tag() {
        let store = FakeAppStorage::new();
        let mut tag_list = TagList::new(store, FileSnapshot::default());
        let mut dir = empty_directory();

        let id = tag_list.create_new_tag("NewTag").unwrap();
        tag_list.save_tag(id).unwrap();

        let mut history = History::new(50);
        history.push(Box::new(CreateTagCommand {
            tag_id: id,
            tag_name: "NewTag".to_string(),
            color_index: tag_list.get_tag(id).unwrap().color_index(),
        }));

        {
            let mut ctx = UndoContext {
                directory: &mut dir,
                tag_list: &mut tag_list,
            };
            history.undo(&mut ctx).unwrap();
        }
        assert!(tag_list.get_tag(id).is_none());
    }

    #[test]
    fn redo_create_tag_recreates_tag() {
        let store = FakeAppStorage::new();
        let mut tag_list = TagList::new(store, FileSnapshot::default());
        let mut dir = empty_directory();

        let id = tag_list.create_new_tag("NewTag").unwrap();
        let color_index = tag_list.get_tag(id).unwrap().color_index();
        tag_list.save_tag(id).unwrap();

        let mut history = History::new(50);
        history.push(Box::new(CreateTagCommand {
            tag_id: id,
            tag_name: "NewTag".to_string(),
            color_index,
        }));

        {
            let mut ctx = UndoContext {
                directory: &mut dir,
                tag_list: &mut tag_list,
            };
            history.undo(&mut ctx).unwrap();
        }
        assert!(tag_list.get_tag(id).is_none());

        {
            let mut ctx = UndoContext {
                directory: &mut dir,
                tag_list: &mut tag_list,
            };
            history.redo(&mut ctx).unwrap();
        }
        assert!(tag_list.get_tag(id).is_some());
        assert!(tag_list.get_tag(id).unwrap().is_stored());
    }

    // --- SaveTagCommand ---

    #[test]
    fn undo_save_tag_unsaves_it() {
        let store = FakeAppStorage::new();
        let mut tag_list = TagList::new(store, FileSnapshot::default());
        let mut dir = empty_directory();

        let id = tag_list.create_new_tag("NewTag").unwrap();
        assert!(!tag_list.get_tag(id).unwrap().is_stored());

        tag_list.save_tag(id).unwrap();
        let color_index = tag_list.get_tag(id).unwrap().color_index();
        assert!(tag_list.get_tag(id).unwrap().is_stored());

        let mut history = History::new(50);
        history.push(Box::new(SaveTagCommand {
            tag_id: id,
            color_index,
        }));

        {
            let mut ctx = UndoContext {
                directory: &mut dir,
                tag_list: &mut tag_list,
            };
            history.undo(&mut ctx).unwrap();
        }
        assert!(!tag_list.get_tag(id).unwrap().is_stored());
    }

    #[test]
    fn redo_save_tag_saves_it_again() {
        let store = FakeAppStorage::new();
        let mut tag_list = TagList::new(store, FileSnapshot::default());
        let mut dir = empty_directory();

        let id = tag_list.create_new_tag("NewTag").unwrap();
        tag_list.save_tag(id).unwrap();
        let color_index = tag_list.get_tag(id).unwrap().color_index();

        let mut history = History::new(50);
        history.push(Box::new(SaveTagCommand {
            tag_id: id,
            color_index,
        }));

        {
            let mut ctx = UndoContext {
                directory: &mut dir,
                tag_list: &mut tag_list,
            };
            history.undo(&mut ctx).unwrap();
        }
        assert!(!tag_list.get_tag(id).unwrap().is_stored());

        {
            let mut ctx = UndoContext {
                directory: &mut dir,
                tag_list: &mut tag_list,
            };
            history.redo(&mut ctx).unwrap();
        }
        assert!(tag_list.get_tag(id).unwrap().is_stored());
    }

    /// Issue #273: after save, undo and redo of a new tag the unsaved tags still lead the
    /// filtered order (the tag grid puts them in their own group).
    #[test]
    fn unsaved_tags_lead_the_grid_after_undo_and_redo_of_a_save() {
        let store = make_store_with_tags(&["pick", "wide"]);
        let mut tag_list = TagList::new(store, snapshot_with_tags(&["wide", "Zork"]));
        let mut dir = empty_directory();
        let id = tag_list.create_new_tag("Mew").unwrap();
        tag_list.save_tag(id).unwrap();
        let color_index = tag_list.get_tag(id).unwrap().color_index();
        let mut history = History::new(50);
        history.push(Box::new(SaveTagCommand {
            tag_id: id,
            color_index,
        }));

        let unsaved_count = |tl: &TagList<FakeAppStorage>| {
            tl.filtered_display_tag_ids()
                .iter()
                .take_while(|&&t| !tl.get_tag(t).unwrap().is_stored())
                .count()
        };
        let unsaved_total = |tl: &TagList<FakeAppStorage>| {
            tl.filtered_display_tag_ids()
                .iter()
                .filter(|&&t| !tl.get_tag(t).unwrap().is_stored())
                .count()
        };
        let mut ctx = UndoContext {
            directory: &mut dir,
            tag_list: &mut tag_list,
        };
        history.undo(&mut ctx).unwrap();
        assert_eq!(unsaved_count(ctx.tag_list), 2, "Mew and Zork");
        history.redo(&mut ctx).unwrap();
        assert_eq!(unsaved_total(ctx.tag_list), 1);
        assert_eq!(
            unsaved_count(ctx.tag_list),
            1,
            "Zork leads, before the stored tags"
        );
    }

    /// Issue #97: saving a tag that is stored already changes nothing, so no step is recorded
    /// and undo leaves the tag stored.
    #[test]
    fn saving_a_stored_tag_again_is_not_a_step() {
        let store = FakeAppStorage::new();
        let mut tag_list = TagList::new(store, FileSnapshot::default());
        let mut dir = empty_directory();
        let id = tag_list.create_new_tag("NewTag").unwrap();
        let mut history = History::new(50);

        // A real save is a step.
        assert!(tag_list.save_tag_once(id).unwrap());
        let color_index = tag_list.get_tag(id).unwrap().color_index();
        history.push(Box::new(SaveTagCommand {
            tag_id: id,
            color_index,
        }));
        let mut ctx = UndoContext {
            directory: &mut dir,
            tag_list: &mut tag_list,
        };
        history.undo(&mut ctx).unwrap();
        assert!(!ctx.tag_list.get_tag(id).unwrap().is_stored());
        history.redo(&mut ctx).unwrap();
        assert!(ctx.tag_list.get_tag(id).unwrap().is_stored());

        // Saving it again reports "already saved": the caller pushes nothing.
        history = History::new(50);
        assert!(!ctx.tag_list.save_tag_once(id).unwrap());
        assert!(!history.can_undo());
        assert!(ctx.tag_list.get_tag(id).unwrap().is_stored());
    }

    // --- StarTagCommand ---

    #[test]
    fn undo_star_tag_unstars_it() {
        let store = make_store_with_tags(&["Action"]);
        let snapshot = snapshot_with_tags(&[]);
        let mut tag_list = TagList::new(store, snapshot);
        let mut dir = empty_directory();

        // Find the stored tag id (it's in the display list but not checked)
        let id = *tag_list.filtered_display_tag_ids().first().unwrap();
        assert!(!tag_list.get_tag(id).unwrap().is_starred());

        tag_list.star_tag(id).unwrap();
        assert!(tag_list.get_tag(id).unwrap().is_starred());

        let mut history = History::new(50);
        history.push(Box::new(StarTagCommand {
            tag_id: id,
            was_starred: false,
        }));

        {
            let mut ctx = UndoContext {
                directory: &mut dir,
                tag_list: &mut tag_list,
            };
            history.undo(&mut ctx).unwrap();
        }
        assert!(!tag_list.get_tag(id).unwrap().is_starred());
    }

    #[test]
    fn redo_star_tag_stars_it_again() {
        let store = make_store_with_tags(&["Action"]);
        let snapshot = snapshot_with_tags(&[]);
        let mut tag_list = TagList::new(store, snapshot);
        let mut dir = empty_directory();

        let id = *tag_list.filtered_display_tag_ids().first().unwrap();
        tag_list.star_tag(id).unwrap();

        let mut history = History::new(50);
        history.push(Box::new(StarTagCommand {
            tag_id: id,
            was_starred: false,
        }));

        {
            let mut ctx = UndoContext {
                directory: &mut dir,
                tag_list: &mut tag_list,
            };
            history.undo(&mut ctx).unwrap();
        }
        assert!(!tag_list.get_tag(id).unwrap().is_starred());

        {
            let mut ctx = UndoContext {
                directory: &mut dir,
                tag_list: &mut tag_list,
            };
            history.redo(&mut ctx).unwrap();
        }
        assert!(tag_list.get_tag(id).unwrap().is_starred());
    }

    /// #728: an undo or redo of a tag-list step the folder's tag file refuses says so, changes
    /// nothing and stays first in line. (A folder in the place of the scratch file a save writes
    /// first stands in for the write-protected card: the tag file is read, but not written.)
    #[test]
    fn a_tag_step_the_tag_file_refuses_says_so_and_changes_nothing() {
        use crate::undo::{UndoError, Undoable};
        type List = TagList<FolderTagStore>;
        type Step = Box<dyn Undoable<FakeAppStorage, FolderTagStore>>;
        let tag_name = || "extra".to_string();
        // Each makes its change on the list, whose folder and name have the tag "extra".
        let star = |list: &mut List| -> Step {
            let tag_id = list.tag_id_by_name("extra").expect("extra");
            list.star_tag(tag_id).expect("star");
            Box::new(StarTagCommand {
                tag_id,
                was_starred: false,
            })
        };
        let save = |list: &mut List| -> Step {
            Box::new(SaveTagCommand {
                tag_id: list.tag_id_by_name("extra").expect("extra"),
                color_index: 1,
            })
        };
        let create = |list: &mut List| -> Step {
            Box::new(CreateTagCommand {
                tag_id: list.tag_id_by_name("extra").expect("extra"),
                tag_name: tag_name(),
                color_index: 1,
            })
        };
        let delete = |list: &mut List| -> Step {
            let tag_id = list.tag_id_by_name("extra").expect("extra");
            list.remove_stored_tag_by_id(tag_id).expect("delete");
            Box::new(DeleteTagCommand {
                tag_id,
                tag_name: tag_name(),
                color_index: 1,
                was_stored: true,
                was_starred: false,
                was_checked: true,
                sort_order: 1,
                selected_order: 1,
            })
        };
        let sync = |list: &mut List| -> Step {
            let extra = list.tag_id_by_name("extra").expect("extra");
            list.set_sync_locked(false);
            list.reorder_tag_to_index(extra, 1);
            let before = list.order_state();
            list.sync_selected_to_display().expect("sync up");
            list.set_sync_locked(true);
            let after = list.order_state();
            assert!(!before.same_as(&after), "setup: the order changes");
            Box::new(SyncTagOrderCommand { before, after })
        };
        type Make<'a> = &'a dyn Fn(&mut List) -> Step;
        let steps: [(&str, Make); 5] = [
            ("star", &star),
            ("save", &save),
            ("create", &create),
            ("delete", &delete),
            ("sync", &sync),
        ];
        for (name, make) in steps {
            for redo in [false, true] {
                let folder = crate::test_support::fresh_dir(&format!("undo-refused-{name}-{redo}"));
                let store = FolderTagStore::for_folder(&folder);
                let mut tag_list = TagList::new(store, FileSnapshot::parse("extra.pick.clip.mp4"));
                let extra = tag_list.tag_id_by_name("extra").expect("from the name");
                tag_list.save_tag(extra).expect("save");
                let mut history = History::new(50);
                history.push(make(&mut tag_list));
                let mut directory = empty_directory();
                if redo {
                    let mut ctx = UndoContext {
                        directory: &mut directory,
                        tag_list: &mut tag_list,
                    };
                    history.undo(&mut ctx).expect("the undo is saved");
                }
                let scratch = folder.join(".frename.tmp");
                std::fs::create_dir(&scratch).expect("no scratch file can be written");

                let state = |list: &List| {
                    let tag = list
                        .tag_id_by_name("extra")
                        .and_then(|id| list.get_tag(id))
                        .map(|t| (t.is_stored(), t.is_starred(), t.is_checked()));
                    let grid: Vec<_> = list.filtered_display_tag_ids().to_vec();
                    let order = list.order_state();
                    (tag, grid, order)
                };
                let (tag, grid, order) = state(&tag_list);
                for _ in 0..2 {
                    let mut ctx = UndoContext {
                        directory: &mut directory,
                        tag_list: &mut tag_list,
                    };
                    let result = if redo {
                        history.redo(&mut ctx)
                    } else {
                        history.undo(&mut ctx)
                    };
                    let what = format!("{name}, redo {redo}");
                    assert!(
                        matches!(result, Err(UndoError::TagsNotSaved(_))),
                        "{what}: {result:?}"
                    );
                    let now = state(&tag_list);
                    assert_eq!((now.0, now.1), (tag, grid.clone()), "{what}");
                    assert!(now.2.same_as(&order), "{what}: the order and the lock");
                }

                // The file can be written again: the step goes through.
                std::fs::remove_dir(&scratch).expect("remove");
                let mut ctx = UndoContext {
                    directory: &mut directory,
                    tag_list: &mut tag_list,
                };
                let result = if redo {
                    history.redo(&mut ctx)
                } else {
                    history.undo(&mut ctx)
                };
                assert!(result.is_ok(), "{name}, redo {redo}: {result:?}");
            }
        }
    }

    /// #730: where the tag file is gone (the card was pulled), the built-in tags are read. An order
    /// that is theirs is not on disk for that: undoing Sync up to it is still refused.
    #[test]
    fn an_undo_to_the_built_in_order_is_refused_where_the_tag_file_is_gone() {
        let folder = crate::test_support::fresh_dir("undo-order-gone");
        let store = FolderTagStore::for_folder(&folder);
        let mut tag_list = TagList::new(store, FileSnapshot::parse("skip.pick.clip.mp4"));
        let before = tag_list.order_state();
        tag_list.sync_selected_to_display().expect("sync up");
        let after = tag_list.order_state();
        assert!(!before.same_as(&after), "setup: the order changes");
        let mut history = History::new(50);
        history.push(Box::new(SyncTagOrderCommand { before, after }));
        std::fs::remove_dir_all(&folder).expect("the folder goes");
        let mut directory = empty_directory();
        let mut ctx = UndoContext {
            directory: &mut directory,
            tag_list: &mut tag_list,
        };
        let result = history.undo(&mut ctx);
        assert!(
            matches!(result, Err(crate::undo::UndoError::TagsNotSaved(_))),
            "{result:?}"
        );
    }

    /// #728: the lock is not in the tag file, so its undo and redo need no write and go through
    /// where the file cannot be written.
    #[test]
    fn the_lock_is_undone_where_the_tag_file_cannot_be_written() {
        let folder = crate::test_support::fresh_dir("undo-lock-refused");
        let store = FolderTagStore::for_folder(&folder);
        let mut tag_list = TagList::new(store, FileSnapshot::parse("pick.clip.mp4"));
        tag_list.set_sync_locked(true);
        let before = tag_list.order_state();
        tag_list.set_sync_locked(false);
        let after = tag_list.order_state();
        let mut history = History::new(50);
        history.push(Box::new(SyncTagOrderCommand { before, after }));
        std::fs::remove_dir_all(&folder).expect("the folder goes");
        let mut directory = empty_directory();
        let mut ctx = UndoContext {
            directory: &mut directory,
            tag_list: &mut tag_list,
        };
        history.undo(&mut ctx).expect("undo");
        assert!(ctx.tag_list.sync_locked());
        history.redo(&mut ctx).expect("redo");
        assert!(!ctx.tag_list.sync_locked());
    }

    /// #761: a drag the tag file refused leaves an order to save. The lock is not in the file, so its
    /// undo and redo go through all the same, and the steps under them stay within reach. That order
    /// is written once the file can be.
    #[test]
    fn the_lock_is_undone_after_a_drag_the_tag_file_refused() {
        let folder = crate::test_support::fresh_dir("undo-lock-after-refused-drag");
        let store = FolderTagStore::for_folder(&folder);
        let mut tag_list = TagList::new(store.clone(), FileSnapshot::parse("pick.skip.clip.mp4"));
        let mut history = History::new(50);
        let skip = tag_list.tag_id_by_name("skip").expect("skip");
        let scratch = folder.join(".frename.tmp");
        std::fs::create_dir(&scratch).expect("no scratch file can be written");
        assert!(!tag_list.reorder_tag_to_index(skip, 0), "refused");
        let step = ReorderTagCommand::new(&tag_list, skip, 1, 0);
        history.push(Box::new(step));
        let before = tag_list.order_state();
        tag_list.set_sync_locked(false);
        let after = tag_list.order_state();
        history.push(Box::new(SyncTagOrderCommand { before, after }));

        let mut directory = empty_directory();
        let mut ctx = UndoContext {
            directory: &mut directory,
            tag_list: &mut tag_list,
        };
        history.undo(&mut ctx).expect("the lock");
        assert!(ctx.tag_list.sync_locked());
        history.redo(&mut ctx).expect("the lock again");
        assert!(!ctx.tag_list.sync_locked());
        std::fs::remove_dir(&scratch).expect("the file is free again");
        history.undo(&mut ctx).expect("the lock");
        let first = store.get_stored_tags().expect("tags").remove(0);
        assert_eq!(first.value(), "skip", "the late order is written");
        history.undo(&mut ctx).expect("the drag");
        assert_eq!(ctx.tag_list.checked_index_of(skip), Some(1));
    }

    /// #761: the same when the grid is not as the lock step left it. The undo of a drag puts the tag
    /// back among the checked tags, so an unchecked tag between them ("skip") can change places.
    #[test]
    fn the_lock_is_undone_after_refused_drags_over_an_unchecked_tag() {
        let folder = crate::test_support::fresh_dir("undo-lock-over-unchecked");
        let store = FolderTagStore::for_folder(&folder);
        let name = FileSnapshot::parse("pick.review.close.clip.mp4");
        let mut tag_list = TagList::new(store, name);
        let mut history = History::new(50);
        std::fs::create_dir(folder.join(".frename.tmp")).expect("no scratch file can be written");
        let drag_to_front =
            |list: &mut TagList<FolderTagStore>, history: &mut History<_, _>, name| {
                let id = list.tag_id_by_name(name).expect("a built-in tag");
                assert!(!list.reorder_tag_to_index(id, 0), "refused");
                history.push(Box::new(ReorderTagCommand::new(list, id, 2, 0)));
            };
        drag_to_front(&mut tag_list, &mut history, "close");
        for locked in [false, true] {
            let before = tag_list.order_state();
            tag_list.set_sync_locked(locked);
            let after = tag_list.order_state();
            history.push(Box::new(SyncTagOrderCommand { before, after }));
        }
        let grid = tag_list.display_tag_names_ordered();
        drag_to_front(&mut tag_list, &mut history, "review");

        let mut directory = empty_directory();
        let mut ctx = UndoContext {
            directory: &mut directory,
            tag_list: &mut tag_list,
        };
        history.undo(&mut ctx).expect("the second drag");
        let moved = ctx.tag_list.display_tag_names_ordered();
        assert_ne!(moved, grid, "setup: an unchecked tag changed places");
        for locked in [false, true] {
            history.undo(&mut ctx).expect("the lock");
            assert_eq!(ctx.tag_list.sync_locked(), locked);
        }
        history.undo(&mut ctx).expect("the first drag");
        assert!(!history.can_undo());
    }

    /// #761: Sync down changes only the file name's order, so its undo needs no save either: also
    /// where the folder has no tag file at all (a locked card).
    #[test]
    fn sync_down_is_undone_after_a_refused_drag_with_no_tag_file() {
        let folder = crate::test_support::fresh_dir("undo-sync-down-refused");
        std::fs::create_dir(folder.join(".frename.tmp")).expect("no scratch file can be written");
        let store = FolderTagStore::for_folder(&folder);
        let mut tag_list = TagList::new(store, FileSnapshot::parse("wide.pick.clip.mp4"));
        let mut history = History::new(50);
        let before = tag_list.order_state();
        tag_list.sync_display_to_selected();
        tag_list.set_sync_locked(true);
        let after = tag_list.order_state();
        assert!(!before.same_as(&after), "setup: the order changes");
        history.push(Box::new(SyncTagOrderCommand { before, after }));
        let wide = tag_list.tag_id_by_name("wide").expect("wide");
        assert!(!tag_list.reorder_tag_to_index(wide, 0), "refused");
        let step = ReorderTagCommand::new(&tag_list, wide, 1, 0);
        history.push(Box::new(step));

        let mut directory = empty_directory();
        let mut ctx = UndoContext {
            directory: &mut directory,
            tag_list: &mut tag_list,
        };
        history.undo(&mut ctx).expect("the drag");
        history.undo(&mut ctx).expect("Sync down");
        assert_eq!(
            ctx.tag_list.file_snapshot().file_name(),
            "wide.pick.clip.mp4"
        );
        assert!(!ctx.tag_list.sync_locked());
    }

    /// #769: a refused Sync up changes nothing, so a tag starred later does not write its order.
    #[test]
    fn a_refused_sync_up_is_not_saved_by_a_later_star() {
        let folder = crate::test_support::fresh_dir("refused-sync-up");
        let store = FolderTagStore::for_folder(&folder);
        let name = FileSnapshot::parse("skip.pick.clip.mp4");
        let mut tag_list = TagList::new(store.clone(), name);
        let before = tag_list.order_state();
        let on_disk = tag_list.display_tag_names_ordered();
        let scratch = folder.join(".frename.tmp");
        std::fs::create_dir(&scratch).expect("no scratch file can be written");
        assert!(tag_list.sync_selected_to_display().is_err(), "refused");
        assert!(tag_list.order_state().same_as(&before), "nothing changed");

        std::fs::remove_dir(&scratch).expect("the file is free again");
        let wide = tag_list.tag_id_by_name("wide").expect("wide");
        tag_list.star_tag(wide).expect("star");
        let list = TagList::new(store, FileSnapshot::parse("clip.mp4"));
        assert_eq!(list.display_tag_names_ordered(), on_disk);
    }

    /// The undo of a reorder moves the list even when the tag file refuses it (#755). The next undo
    /// that saves the order writes it, also when it changes only the lock.
    #[test]
    fn an_order_the_tag_file_refused_is_written_by_the_next_undo() {
        let folder = crate::test_support::fresh_dir("undo-order-late");
        let store = FolderTagStore::for_folder(&folder);
        let in_file = |store: &FolderTagStore| -> Vec<String> {
            let tags = store.get_stored_tags().expect("tags");
            let names = tags.iter().map(|t| t.value().to_string());
            names.filter(|n| n == "pick" || n == "skip").collect()
        };
        assert_eq!(in_file(&store), ["pick", "skip"]);
        let mut tag_list = TagList::new(store.clone(), FileSnapshot::parse("pick.skip.clip.mp4"));
        let mut history = History::new(50);
        tag_list.set_sync_locked(false);
        let before = tag_list.order_state();
        tag_list.set_sync_locked(true);
        let after = tag_list.order_state();
        history.push(Box::new(SyncTagOrderCommand { before, after }));
        let skip = tag_list.tag_id_by_name("skip").expect("skip");
        assert!(tag_list.reorder_tag_to_index(skip, 0));
        let step = ReorderTagCommand::new(&tag_list, skip, 1, 0);
        history.push(Box::new(step));
        assert_eq!(in_file(&store), ["skip", "pick"], "setup: saved");

        let file = folder.join(".frename");
        let kept = std::fs::read(&file).expect("the tag file");
        std::fs::remove_file(&file).expect("remove");
        std::fs::create_dir(&file).expect("a folder cannot be written as a file");
        let mut directory = empty_directory();
        let mut ctx = UndoContext {
            directory: &mut directory,
            tag_list: &mut tag_list,
        };
        history.undo(&mut ctx).expect("the list moves");
        std::fs::remove_dir(&file).expect("remove");
        std::fs::write(&file, kept).expect("the file is free again");

        history.undo(&mut ctx).expect("the lock");
        assert_eq!(in_file(&store), ["pick", "skip"]);
    }

    #[test]
    fn navigate_command_undo_fails_gracefully_when_file_not_found() {
        let dir_path = PathBuf::from("C:/test");
        let files = vec![File::from_path(
            dir_path.join("a.mp4"),
            SystemTime::UNIX_EPOCH,
        )];
        let file_a_id = files[0].id();
        let mut directory = Directory::with_files(&dir_path, files, FakeAppStorage::new());
        directory.select_index(0);

        let store = FakeAppStorage::new();
        let mut tag_list = TagList::new(store, FileSnapshot::default());

        let mut history = History::new(50);
        // Use a bogus to_file_id that doesn't exist in the directory (redo would fail)
        // For undo: file_id must exist so the rename reverts, but then select_by_id(file_id) is used.
        // Test that redo fails when to_file_id is bogus.
        let bogus_id = FileId::new();
        history.push(Box::new(NavigateFileCommand {
            file_id: file_a_id,
            to_file_id: bogus_id,
            path_before: dir_path.join("a.mp4"),
            path_after: dir_path.join("a.mp4"),
            snapshot_before: FileSnapshot::new(vec![], "a", "mp4", "a.mp4"),
            snapshot_after: FileSnapshot::new(vec![], "a", "mp4", "a.mp4"),
        }));

        {
            let mut ctx = UndoContext {
                directory: &mut directory,
                tag_list: &mut tag_list,
            };
            history.undo(&mut ctx).unwrap(); // undo selects file_a_id — succeeds
        }
        // redo should fail: to_file_id is bogus
        let mut ctx = UndoContext {
            directory: &mut directory,
            tag_list: &mut tag_list,
        };
        let result = history.redo(&mut ctx);
        assert!(result.is_err());
        // Stack unchanged after error
        assert!(history.can_redo());
    }

    // --- Markers ---

    fn marker_list() -> TagList<FakeAppStorage> {
        let mut snapshot = snapshot_with_tags(&[]);
        snapshot.set_markers(Some(Vec::new()));
        TagList::new(FakeAppStorage::new(), snapshot)
    }

    fn run(
        history: &mut History<FakeAppStorage, FakeAppStorage>,
        tag_list: &mut TagList<FakeAppStorage>,
        undo: bool,
    ) {
        let mut dir = empty_directory();
        let mut ctx = UndoContext {
            directory: &mut dir,
            tag_list,
        };
        if undo {
            history.undo(&mut ctx).unwrap();
        } else {
            history.redo(&mut ctx).unwrap();
        }
    }

    #[test]
    fn undoing_an_added_marker_removes_it_and_redo_brings_back_its_name() {
        let mut tag_list = marker_list();
        let mut history = History::new(50);
        let marker = Marker::new(1_000);
        let guid = marker.guid.clone().unwrap();
        tag_list.add_marker(marker.clone());
        history.push(Box::new(AddMarkerCommand { marker }));
        tag_list.update_marker(&guid, |m| m.name = "Typed after adding".to_string());

        run(&mut history, &mut tag_list, true);
        assert_eq!(tag_list.markers().unwrap().len(), 0);
        run(&mut history, &mut tag_list, false);
        assert_eq!(tag_list.marker(&guid).unwrap().name, "Typed after adding");
        // Redo again after another undo cannot duplicate it.
        run(&mut history, &mut tag_list, true);
        run(&mut history, &mut tag_list, false);
        assert_eq!(tag_list.markers().unwrap().len(), 1);
    }

    #[test]
    fn undoing_a_delete_restores_the_marker() {
        let mut tag_list = marker_list();
        let mut history = History::new(50);
        let mut marker = Marker::new(2_000);
        marker.name = "Keep".to_string();
        let guid = marker.guid.clone().unwrap();
        tag_list.add_marker(marker);
        let removed = tag_list.remove_marker(&guid).unwrap();
        history.push(Box::new(DeleteMarkerCommand { marker: removed }));

        run(&mut history, &mut tag_list, true);
        assert_eq!(tag_list.marker(&guid).unwrap().name, "Keep");
        run(&mut history, &mut tag_list, false);
        assert!(tag_list.marker(&guid).is_none());
    }

    #[test]
    fn color_and_duration_changes_undo_and_redo() {
        let mut tag_list = marker_list();
        let mut history = History::new(50);
        let marker = Marker::new(0);
        let guid = marker.guid.clone().unwrap();
        tag_list.add_marker(marker);
        tag_list.update_marker(&guid, |m| m.color = MarkerColor::Red);
        history.push(Box::new(SetMarkerColorCommand {
            guid: guid.clone(),
            old: MarkerColor::Green,
            new: MarkerColor::Red,
            was_ai: false,
        }));
        tag_list.update_marker(&guid, |m| m.duration_ms = 1_500);
        history.push(Box::new(SetMarkerSpanCommand {
            guid: guid.clone(),
            old: (0, 0),
            new: (0, 1_500),
            was_ai: false,
        }));

        run(&mut history, &mut tag_list, true);
        assert_eq!(tag_list.marker(&guid).unwrap().duration_ms, 0);
        run(&mut history, &mut tag_list, true);
        assert_eq!(tag_list.marker(&guid).unwrap().color, MarkerColor::Green);
        run(&mut history, &mut tag_list, false);
        run(&mut history, &mut tag_list, false);
        let back = tag_list.marker(&guid).unwrap();
        assert_eq!((back.color, back.duration_ms), (MarkerColor::Red, 1_500));
    }

    #[test]
    fn a_range_added_moved_and_resized_undoes_step_by_step() {
        let mut tag_list = marker_list();
        let mut history = History::new(50);
        // Held F2: one step adds the marker with its length.
        let mut marker = Marker::new(41_000);
        marker.duration_ms = 6_000;
        let guid = marker.guid.clone().unwrap();
        tag_list.add_marker(marker.clone());
        history.push(Box::new(AddMarkerCommand { marker }));
        // A handle drag moves the start; another resizes it back to a point.
        tag_list.update_marker(&guid, |m| (m.start_ms, m.duration_ms) = (40_000, 7_000));
        history.push(Box::new(SetMarkerSpanCommand {
            guid: guid.clone(),
            old: (41_000, 6_000),
            new: (40_000, 7_000),
            was_ai: false,
        }));
        tag_list.update_marker(&guid, |m| m.duration_ms = 0);
        history.push(Box::new(SetMarkerSpanCommand {
            guid: guid.clone(),
            old: (40_000, 7_000),
            new: (40_000, 0),
            was_ai: false,
        }));
        let span = |tag_list: &TagList<FakeAppStorage>| {
            tag_list.marker(&guid).map(|m| (m.start_ms, m.duration_ms))
        };

        run(&mut history, &mut tag_list, true);
        assert_eq!(span(&tag_list), Some((40_000, 7_000)));
        run(&mut history, &mut tag_list, true);
        assert_eq!(span(&tag_list), Some((41_000, 6_000)));
        run(&mut history, &mut tag_list, true);
        assert_eq!(span(&tag_list), None);
        run(&mut history, &mut tag_list, false);
        assert_eq!(span(&tag_list), Some((41_000, 6_000)));
        run(&mut history, &mut tag_list, false);
        run(&mut history, &mut tag_list, false);
        assert_eq!(span(&tag_list), Some((40_000, 0)));
    }

    #[test]
    fn undoing_a_paste_keeps_the_markers_added_after_it() {
        let mut tag_list = marker_list();
        let mut history = History::new(50);
        let before = tag_list.file_snapshot();
        let after = snapshot_with_tags(&["Pasted"]);
        tag_list.reinitialize_from_snapshot(after.clone());
        history.push(Box::new(PasteTagsCommand {
            snapshot_before: before,
            snapshot_after: after,
        }));
        let marker = Marker::new(500);
        tag_list.add_marker(marker.clone());

        run(&mut history, &mut tag_list, true);
        run(&mut history, &mut tag_list, false);
        assert_eq!(tag_list.markers().unwrap(), [marker]);
    }

    #[test]
    fn the_snapshot_of_a_tag_list_keeps_its_markers() {
        let mut snapshot = snapshot_with_tags(&["A"]);
        let markers = vec![Marker::new(3_000), Marker::new(1_000)];
        snapshot.set_markers(Some(markers.clone()));
        let tag_list = TagList::new(FakeAppStorage::new(), snapshot);
        let back = tag_list.file_snapshot();
        let mut sorted = markers;
        crate::sort_markers(&mut sorted);
        assert_eq!(back.markers(), Some(sorted.as_slice()));
        assert_eq!(
            TagList::new(FakeAppStorage::new(), snapshot_with_tags(&[]))
                .file_snapshot()
                .markers(),
            None
        );
    }

    /// Turning a video: undo turns it back, redo turns it again. Tests run with the in-memory
    /// file tagger, so the turns are kept in memory; the file tagger's own tests cover disk.
    #[test]
    fn undo_and_redo_turn_the_video() {
        use crate::undo::RotateVideoCommand;
        use crate::{FileTagger, Rotation};

        let fixture = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/wide.mov");
        let dir = crate::test_support::fresh_dir("undo-rotate");
        let path = dir.join("clip.mov");
        std::fs::copy(fixture, &path).expect("copy");

        let file = File::from_path(path.clone(), SystemTime::UNIX_EPOCH);
        let id = file.id();
        let mut directory = Directory::with_files(&dir, vec![file], FakeAppStorage::new());
        let mut tag_list = TagList::new(FakeAppStorage::new(), FileSnapshot::default());
        let mut history = History::new(50);

        FileTagger::rotate_video(&path, -1).expect("rotate");
        history.push(Box::new(RotateVideoCommand {
            file: id,
            path: path.clone(),
            quarter_turns: -1,
        }));
        let degrees = || FileTagger::video_rotation(&path).map(Rotation::degrees);
        assert_eq!(degrees(), Ok(270));

        assert!(history.undo_turns_a_video());
        assert!(!history.redo_turns_a_video());
        let mut ctx = UndoContext {
            directory: &mut directory,
            tag_list: &mut tag_list,
        };
        history.undo(&mut ctx).expect("undo");
        assert_eq!(degrees(), Ok(0));
        assert!(history.redo_turns_a_video());
        history.redo(&mut ctx).expect("redo");
        assert_eq!(degrees(), Ok(270));
    }

    #[test]
    fn a_step_says_whether_it_edits_the_open_video_or_moves_to_another_file() {
        let mut history: History<FakeAppStorage, FakeAppStorage> = History::new(50);
        assert!(!history.undo_edits_open_video());
        history.push(Box::new(AddMarkerCommand {
            marker: Marker::new(1_000),
        }));
        assert!(history.undo_edits_open_video());
        assert!(!history.undo_switches_file());
        history.push(Box::new(NavigateFileCommand {
            file_id: File::from_path(PathBuf::from("/x/a.mp4"), SystemTime::UNIX_EPOCH).id(),
            to_file_id: File::from_path(PathBuf::from("/x/b.mp4"), SystemTime::UNIX_EPOCH).id(),
            path_before: PathBuf::from("/x/a.mp4"),
            path_after: PathBuf::from("/x/a.mp4"),
            snapshot_before: FileSnapshot::default(),
            snapshot_after: FileSnapshot::default(),
        }));
        assert!(!history.undo_edits_open_video());
        assert!(history.undo_switches_file());
        assert!(!history.redo_edits_open_video());
        assert!(!history.redo_switches_file());
    }

    /// #602: only a move whose save renamed the clip left renames a file when redone; the app
    /// unloads the player first for that one.
    #[test]
    fn a_move_says_whether_its_redo_renames_a_file() {
        for (after, renames) in [("a.mp4", false), ("pick.a.mp4", true)] {
            let dir = crate::test_support::fresh_dir(&format!("undo-redo-renames-{renames}"));
            let (a, b) = (dir.join("a.mp4"), dir.join("b.mp4"));
            let path_after = dir.join(after);
            std::fs::write(&path_after, []).expect("the clip as saved");
            std::fs::write(&b, []).expect("the clip moved to");
            let a_file = File::from_path(a.clone(), SystemTime::UNIX_EPOCH);
            let b_file = File::from_path(b, SystemTime::UNIX_EPOCH);
            let (a_id, b_id) = (a_file.id(), b_file.id());
            let mut directory =
                Directory::with_files(&dir, vec![a_file, b_file], FakeAppStorage::new());
            let mut tag_list = TagList::new(FakeAppStorage::new(), FileSnapshot::default());
            let mut history: History<FakeAppStorage, FakeAppStorage> = History::new(50);
            history.push(Box::new(NavigateFileCommand {
                file_id: a_id,
                to_file_id: b_id,
                path_before: a,
                path_after,
                snapshot_before: FileSnapshot::default(),
                snapshot_after: FileSnapshot::default(),
            }));
            assert!(!history.redo_renames_file(), "nothing to redo yet");
            let mut ctx = UndoContext {
                directory: &mut directory,
                tag_list: &mut tag_list,
            };
            history.undo(&mut ctx).expect("undo");
            assert_eq!(history.redo_renames_file(), renames, "{after}");
        }
    }

    // --- Issue #139: rename, comment, marker name, sync ---

    #[test]
    fn rename_command_puts_the_old_and_new_name_back() {
        let mut tag_list = TagList::new(FakeAppStorage::new(), snapshot_with_tags(&["a"]));
        let before = tag_list.file_snapshot();
        let name_before = before.file_name();
        let after = FileSnapshot::new(vec!["a".into()], "renamed", "mp4", "renamed.mp4");
        let name_after = after.file_name();
        assert_ne!(name_before, name_after);
        tag_list.reinitialize_from_snapshot(after.clone());
        let mut history = History::new(50);
        history.push(Box::new(RenameFileCommand {
            snapshot_before: before,
            snapshot_after: after,
        }));

        run(&mut history, &mut tag_list, true);
        assert_eq!(tag_list.file_snapshot().file_name(), name_before);
        run(&mut history, &mut tag_list, false);
        assert_eq!(tag_list.file_snapshot().file_name(), name_after);
    }

    #[test]
    fn comment_command_restores_the_comment_and_redoes_it() {
        let mut tag_list = TagList::new(FakeAppStorage::new(), snapshot_with_tags(&[]));
        let before = tag_list.file_snapshot();
        tag_list.set_comment("a note".to_string());
        let after = tag_list.file_snapshot();
        let mut history = History::new(50);
        history.push(Box::new(SetCommentCommand {
            snapshot_before: before,
            snapshot_after: after,
        }));

        run(&mut history, &mut tag_list, true);
        assert_eq!(tag_list.comment(), "");
        run(&mut history, &mut tag_list, false);
        assert_eq!(tag_list.comment(), "a note");
    }

    /// A tag that is only in the file name (not one of the folder's tags) keeps its id when a
    /// later step (a comment) builds the tag list again, so the step that removed it is still
    /// undone and the steps under it stay reachable (#619).
    #[test]
    fn removing_a_name_only_tag_is_undone_after_a_comment_step() {
        let mut tag_list = TagList::new(FakeAppStorage::new(), snapshot_with_tags(&["rough"]));
        let mut dir = empty_directory();
        let id = tag_list.tag_id_by_name("rough").expect("the name's tag");
        assert!(tag_list.toggle_by_id(id));
        let mut history = History::new(50);
        history.push(Box::new(ToggleTagCommand::new(&tag_list, id, true)));
        let before = tag_list.file_snapshot();
        tag_list.set_comment("a note".to_string());
        let after = tag_list.file_snapshot();
        history.push(Box::new(SetCommentCommand {
            snapshot_before: before,
            snapshot_after: after,
        }));
        let mut ctx = UndoContext {
            directory: &mut dir,
            tag_list: &mut tag_list,
        };
        history.undo(&mut ctx).expect("the comment");
        let second = history.undo(&mut ctx);
        assert!(second.is_ok(), "the removed tag comes back");
        assert!(tag_list
            .tag_id_by_name("rough")
            .and_then(|id| tag_list.get_tag(id))
            .is_some_and(|t| t.is_checked()));
    }

    /// The same after leaving the clip and Ctrl+Z of the move: the clip is opened again, which
    /// builds its tag list anew (#619).
    #[test]
    fn removing_a_name_only_tag_is_undone_after_the_clip_was_opened_again() {
        let mut tag_list = TagList::new(FakeAppStorage::new(), snapshot_with_tags(&["rough"]));
        let mut dir = empty_directory();
        let id = tag_list.tag_id_by_name("rough").expect("the name's tag");
        assert!(tag_list.toggle_by_id(id));
        let mut history = History::new(50);
        history.push(Box::new(ToggleTagCommand::new(&tag_list, id, true)));
        // Left and opened again (an undo of the move reopens it from its row).
        let mut tag_list = TagList::new(FakeAppStorage::new(), tag_list.file_snapshot());
        let mut ctx = UndoContext {
            directory: &mut dir,
            tag_list: &mut tag_list,
        };
        let undo = history.undo(&mut ctx);
        assert!(undo.is_ok(), "the removed tag comes back");
    }

    /// A name-only tag put back after the clip was opened again takes its old place in the name,
    /// and Ctrl+Y takes it out again (#619).
    #[test]
    fn a_name_only_tag_comes_back_in_its_place_and_redo_removes_it() {
        let mut tag_list = TagList::new(
            FakeAppStorage::new(),
            snapshot_with_tags(&["first", "rough", "last"]),
        );
        let mut dir = empty_directory();
        let id = tag_list.tag_id_by_name("rough").expect("the name's tag");
        assert!(tag_list.toggle_by_id(id));
        let mut history = History::new(50);
        history.push(Box::new(ToggleTagCommand::new(&tag_list, id, true)));
        let mut tag_list = TagList::new(FakeAppStorage::new(), tag_list.file_snapshot());
        assert_eq!(tag_list.file_snapshot().tags(), ["first", "last"]);
        let mut ctx = UndoContext {
            directory: &mut dir,
            tag_list: &mut tag_list,
        };
        history.undo(&mut ctx).expect("the tag comes back");
        assert_eq!(
            ctx.tag_list.file_snapshot().tags(),
            ["first", "rough", "last"]
        );
        history.redo(&mut ctx).expect("and goes again");
        assert_eq!(ctx.tag_list.file_snapshot().tags(), ["first", "last"]);
    }

    /// A name-only tag still in the name after the list was built again (a later comment undone)
    /// has a new id: the step finds it by its name, and undo and redo keep working (#619).
    #[test]
    fn a_name_only_tag_still_in_the_name_is_found_after_a_rebuild() {
        let mut tag_list = TagList::new(FakeAppStorage::new(), snapshot_with_tags(&["rough"]));
        let mut dir = empty_directory();
        let id = tag_list.tag_id_by_name("rough").expect("the name's tag");
        assert!(tag_list.toggle_by_id(id));
        let mut history = History::new(50);
        history.push(Box::new(ToggleTagCommand::new(&tag_list, id, true)));
        let mut ctx = UndoContext {
            directory: &mut dir,
            tag_list: &mut tag_list,
        };
        history.undo(&mut ctx).expect("back in the name");
        // Built again from the name, which holds the tag: a new id.
        let snapshot = ctx.tag_list.file_snapshot();
        ctx.tag_list.reinitialize_from_snapshot(snapshot);
        assert_ne!(ctx.tag_list.tag_id_by_name("rough"), Some(id));
        history.redo(&mut ctx).expect("found by its name");
        assert!(ctx.tag_list.file_snapshot().tags().is_empty());
    }

    /// A folder tag that differs only in capitals ("Rough") does not keep the clip's own "rough"
    /// from coming back (#619).
    #[test]
    fn a_name_only_tag_comes_back_beside_a_folder_tag_in_other_capitals() {
        let store = FakeAppStorage::new()
            .add_stored_tag(StoredTag::with_all(Uuid::new_v4(), "Rough", 1, false), 0);
        let mut tag_list = TagList::new(store.clone(), snapshot_with_tags(&["rough"]));
        let mut dir = empty_directory();
        let id = tag_list
            .tag_id_named_exactly("rough")
            .expect("the name's own tag");
        assert!(tag_list.toggle_by_id(id));
        let mut history = History::new(50);
        history.push(Box::new(ToggleTagCommand::new(&tag_list, id, true)));
        let mut tag_list = TagList::new(store, tag_list.file_snapshot());
        let mut ctx = UndoContext {
            directory: &mut dir,
            tag_list: &mut tag_list,
        };
        history.undo(&mut ctx).expect("the tag comes back");
        assert_eq!(ctx.tag_list.file_snapshot().tags(), ["rough"]);
    }

    /// #627: moving a name-only tag in the name, then a later step that builds the list again
    /// (an undone comment): Ctrl+Z of the move finds the tag by its name and moves it back.
    #[test]
    fn a_reorder_of_a_name_only_tag_is_undone_after_a_rebuild() {
        let mut tag_list = TagList::new(
            FakeAppStorage::new(),
            snapshot_with_tags(&["a", "rough", "b"]),
        );
        let mut dir = empty_directory();
        let id = tag_list.tag_id_by_name("rough").expect("the name's tag");
        let from = tag_list.checked_index_of(id).expect("checked");
        tag_list.reorder_tag_to_index(id, 0);
        let to = tag_list.checked_index_of(id).expect("checked");
        let mut history = History::new(50);
        history.push(Box::new(ReorderTagCommand::new(&tag_list, id, from, to)));
        assert_eq!(tag_list.file_snapshot().tags(), ["rough", "a", "b"]);
        let before = tag_list.file_snapshot();
        tag_list.set_comment("a note".to_string());
        let after = tag_list.file_snapshot();
        history.push(Box::new(SetCommentCommand {
            snapshot_before: before,
            snapshot_after: after,
        }));
        let mut ctx = UndoContext {
            directory: &mut dir,
            tag_list: &mut tag_list,
        };
        history
            .undo(&mut ctx)
            .expect("the comment, which builds the list again");
        assert_ne!(ctx.tag_list.tag_id_by_name("rough"), Some(id));
        history.undo(&mut ctx).expect("the move, found by name");
        assert_eq!(ctx.tag_list.file_snapshot().tags(), ["a", "rough", "b"]);
    }

    /// #627: deleting a "+" tag, then a comment; Ctrl+Z twice (the second builds the list again,
    /// giving the tag a new id) and Ctrl+Y twice: the redo of the delete finds the tag by name.
    #[test]
    fn the_redo_of_a_deleted_name_only_tag_finds_it_after_a_rebuild() {
        let mut tag_list = TagList::new(
            FakeAppStorage::new(),
            snapshot_with_tags(&["rough", "last"]),
        );
        let mut dir = empty_directory();
        let before_delete = tag_list.file_snapshot();
        let id = tag_list.tag_id_by_name("rough").expect("the name's tag");
        let (name, color, stored, starred, checked, sort, selected) =
            tag_list.capture_delete_data(id).expect("data");
        tag_list.remove_stored_tag_by_id(id).expect("deleted");
        let mut history = History::new(50);
        history.push(Box::new(DeleteTagCommand {
            tag_id: id,
            tag_name: name,
            color_index: color,
            was_stored: stored,
            was_starred: starred,
            was_checked: checked,
            sort_order: sort,
            selected_order: selected,
        }));
        let before = tag_list.file_snapshot();
        tag_list.set_comment("a note".to_string());
        let after = tag_list.file_snapshot();
        history.push(Box::new(SetCommentCommand {
            snapshot_before: before,
            snapshot_after: after,
        }));
        let mut ctx = UndoContext {
            directory: &mut dir,
            tag_list: &mut tag_list,
        };
        history.undo(&mut ctx).expect("the comment");
        history.undo(&mut ctx).expect("the delete");
        // Back in the name (its place after a rebuild is #636).
        let mut tags = ctx.tag_list.file_snapshot().tags().to_vec();
        tags.sort();
        let mut expected = before_delete.tags().to_vec();
        expected.sort();
        assert_eq!(tags, expected);
        // Built again from the name, which holds the tag again: a new id.
        let snapshot = ctx.tag_list.file_snapshot();
        ctx.tag_list.reinitialize_from_snapshot(snapshot);
        assert_ne!(ctx.tag_list.tag_id_by_name("rough"), Some(id));
        history
            .redo(&mut ctx)
            .expect("the delete again, found by name");
        assert_eq!(ctx.tag_list.file_snapshot().tags(), ["last"]);
    }

    /// #627: a name-only "commented" is removed; after the clip is opened again a comment saves
    /// "commented" as a folder tag (with comments in the video). Undoing the comment, then the
    /// removal, finds the tag by its name and checks it again.
    #[test]
    fn a_removed_tag_that_became_a_folder_tag_is_brought_back() {
        let store = FakeAppStorage::new();
        let mut tag_list = TagList::new(store.clone(), snapshot_with_tags(&["commented", "last"]));
        let mut dir = empty_directory();
        let id = tag_list
            .tag_id_by_name("commented")
            .expect("the name's tag");
        assert!(tag_list.toggle_by_id(id));
        let mut history = History::new(50);
        history.push(Box::new(ToggleTagCommand::new(&tag_list, id, true)));
        let mut tag_list = TagList::new(store, tag_list.file_snapshot());
        let before = tag_list.file_snapshot();
        tag_list.set_comment("a note".to_string());
        tag_list.set_checked_by_name("commented", true);
        let after = tag_list.file_snapshot();
        history.push(Box::new(SetCommentCommand {
            snapshot_before: before,
            snapshot_after: after,
        }));
        let mut ctx = UndoContext {
            directory: &mut dir,
            tag_list: &mut tag_list,
        };
        history.undo(&mut ctx).expect("the comment");
        history.undo(&mut ctx).expect("the removal, found by name");
        let tags = ctx.tag_list.file_snapshot().tags().to_vec();
        assert!(tags.iter().any(|t| t == "commented"), "{tags:?}");
    }

    #[test]
    fn marker_name_command_undoes_and_redoes_the_name() {
        let mut tag_list = marker_list();
        let marker = Marker::new(0);
        let guid = marker.guid.clone().unwrap();
        tag_list.add_marker(marker);
        tag_list.update_marker(&guid, |m| m.name = "hello".to_string());
        let mut history = History::new(50);
        history.push(Box::new(SetMarkerNameCommand {
            guid: guid.clone(),
            old: String::new(),
            new: "hello".to_string(),
            was_ai: false,
        }));

        run(&mut history, &mut tag_list, true);
        assert_eq!(tag_list.marker(&guid).unwrap().name, "");
        run(&mut history, &mut tag_list, false);
        assert_eq!(tag_list.marker(&guid).unwrap().name, "hello");
    }

    #[test]
    fn marker_text_command_undoes_and_redoes_the_name_and_comment_together() {
        let mut tag_list = marker_list();
        let mut marker = Marker::new(0);
        marker.comment = "mine".to_string();
        // An AI marker: the change makes it the editor's, the undo the AI's again (#388).
        marker.ai = true;
        let guid = marker.guid.clone().unwrap();
        tag_list.add_marker(marker);
        let new = ("Lion".to_string(), "mine\nA lion walks past.".to_string());
        tag_list.update_marker(&guid, |m| {
            ((m.name, m.comment), m.ai) = (new.clone(), false)
        });
        let mut history = History::new(50);
        history.push(Box::new(SetMarkerTextCommand {
            guid: guid.clone(),
            old: (String::new(), "mine".to_string()),
            new: new.clone(),
            was_ai: true,
        }));

        run(&mut history, &mut tag_list, true);
        let undone = tag_list.marker(&guid).unwrap();
        assert_eq!(
            (undone.name.as_str(), undone.comment.as_str(), undone.ai),
            ("", "mine", true)
        );
        run(&mut history, &mut tag_list, false);
        let redone = tag_list.marker(&guid).unwrap();
        assert_eq!((redone.name.clone(), redone.comment.clone()), new);
        assert!(!redone.ai);
    }

    #[test]
    fn sync_command_restores_the_orders_and_the_lock() {
        let store = make_store_with_tags(&["Action", "Comedy", "Summer"]);
        let mut tag_list = TagList::new(store, snapshot_with_tags(&["Action", "Comedy", "Summer"]));
        tag_list.set_sync_locked(false);
        let id_action = tag_list.checked_tag_id_at(0).unwrap();
        // Make the file name's order differ from the grid's, then sync it into the grid.
        tag_list.reorder_tag_to_index(id_action, 2);
        let before = tag_list.order_state();
        let grid_before = tag_list.filtered_display_tag_ids().to_vec();
        tag_list.sync_selected_to_display().unwrap();
        tag_list.set_sync_locked(true);
        let after = tag_list.order_state();
        assert_ne!(tag_list.filtered_display_tag_ids(), grid_before);

        let mut history = History::new(50);
        history.push(Box::new(SyncTagOrderCommand { before, after }));
        run(&mut history, &mut tag_list, true);
        assert_eq!(tag_list.filtered_display_tag_ids(), grid_before);
        assert!(!tag_list.sync_locked());
        run(&mut history, &mut tag_list, false);
        assert_ne!(tag_list.filtered_display_tag_ids(), grid_before);
        assert!(tag_list.sync_locked());
    }

    #[test]
    fn probe_stale_ids() {
        let store = make_store_with_tags(&["Action", "Comedy"]);
        let mut tag_list = TagList::new(store, snapshot_with_tags(&["Action", "Zed", "Comedy"]));
        let ids_before: Vec<_> = tag_list.filtered_display_tag_ids().to_vec();
        let n = (0..5).filter_map(|i| tag_list.checked_tag_id_at(i)).count();
        let st = tag_list.order_state();
        let snap = tag_list.file_snapshot();
        tag_list.reinitialize_from_snapshot(snap);
        let ids_mid: Vec<_> = tag_list.filtered_display_tag_ids().to_vec();
        tag_list
            .restore_order_state(&tag_list.order_state(), st)
            .unwrap();
        let ids_after: Vec<_> = tag_list.filtered_display_tag_ids().to_vec();
        let n2 = (0..5).filter_map(|i| tag_list.checked_tag_id_at(i)).count();
        eprintln!(
            "PROBE before {} mid {} after {} checked {} -> {}",
            ids_before.len(),
            ids_mid.len(),
            ids_after.len(),
            n,
            n2
        );
        eprintln!("PROBE same ids mid vs after {}", ids_mid == ids_after);
    }

    #[test]
    fn order_state_survives_a_rebuild_with_an_unsaved_tag() {
        let store = make_store_with_tags(&["Action", "Comedy"]);
        let snapshot = snapshot_with_tags(&["Action", "Comedy", "Zed"]);
        let mut tag_list = TagList::new(store, snapshot.clone());
        let state = tag_list.order_state();
        // A rebuild gives the unsaved tag a new id.
        tag_list.reinitialize_from_snapshot(snapshot);
        tag_list
            .restore_order_state(&tag_list.order_state(), state)
            .unwrap();
        assert_eq!(tag_list.file_snapshot().tags(), ["Action", "Comedy", "Zed"]);
        assert_eq!(tag_list.filtered_display_tag_ids().len(), 3);
    }

    #[test]
    fn setting_both_in_out_points_is_one_undo_step() {
        let mut tag_list = marker_list();
        let mut history = History::new(50);
        tag_list.set_segment_start_secs(Some(1.0));
        let old = tag_list.file_snapshot().segment();
        let new = crate::Segment {
            start: Some(3.0),
            end: Some(12.0),
        };
        tag_list.set_segment_start_secs(new.start);
        tag_list.set_segment_end_secs(new.end);
        history.push(Box::new(SetSegmentCommand { old, new }));

        run(&mut history, &mut tag_list, true);
        assert_eq!(
            tag_list.file_snapshot().segment(),
            crate::Segment {
                start: Some(1.0),
                end: None,
            },
            "one undo brings back both points as they were"
        );
        run(&mut history, &mut tag_list, false);
        assert_eq!(tag_list.file_snapshot().segment(), new);
    }

    // --- NavigateFileCommand renames on a real folder ---

    /// A folder with `names` as files (content = the name), and a command that renamed
    /// `before` to `after`. Returns the folder, the directory and the command.
    fn rename_fixture(
        label: &str,
        before: &str,
        after: &str,
    ) -> (
        PathBuf,
        Directory<FakeAppStorage>,
        NavigateFileCommand,
        FileId,
    ) {
        let dir_path = crate::test_support::fresh_dir(&format!("undo-{label}"));
        let file = File::from_path(dir_path.join(after), SystemTime::UNIX_EPOCH);
        let id = file.id();
        let directory = Directory::with_files(&dir_path, vec![file], FakeAppStorage::new());
        let snap = FileSnapshot::new(vec![], "x", "mp4", before);
        let cmd = NavigateFileCommand {
            file_id: id,
            to_file_id: id,
            path_before: dir_path.join(before),
            path_after: dir_path.join(after),
            snapshot_before: snap.clone(),
            snapshot_after: snap,
        };
        (dir_path, directory, cmd, id)
    }

    fn write(path: &std::path::Path, text: &str) {
        std::fs::write(path, text).expect("write");
    }

    /// #421: a tag the file name already holds but a new tag could not have (`AC:DC`) is
    /// unchecked by mistake; Ctrl+Z puts it back, though checking it anew is refused.
    #[test]
    fn undo_puts_back_a_tag_the_file_name_held() {
        let dir_path = crate::test_support::fresh_dir("undo-held-bad-tag");
        let file = File::from_path(dir_path.join("AC:DC.clip.mp4"), SystemTime::UNIX_EPOCH);
        let mut directory = Directory::with_files(&dir_path, vec![file], FakeAppStorage::new());
        let mut tag_list =
            TagList::new(FakeAppStorage::new(), FileSnapshot::parse("AC:DC.clip.mp4"));
        let id = tag_list.tag_id_by_name("AC:DC").expect("tag from the name");
        assert!(tag_list.get_tag(id).unwrap().is_checked());
        assert!(tag_list.toggle_by_id(id), "unchecking works");
        assert!(!tag_list.toggle_by_id(id), "checking it anew is refused");
        let mut history = History::new(50);
        history.push(Box::new(crate::undo::ToggleTagCommand {
            tag_id: id,
            was_checked: true,
            unsaved: None,
        }));
        let mut ctx = UndoContext {
            directory: &mut directory,
            tag_list: &mut tag_list,
        };
        history.undo(&mut ctx).expect("undo");
        assert!(ctx.tag_list.get_tag(id).unwrap().is_checked(), "put back");
    }

    /// #723: an undone move leaves the clip's tags unsaved, and a save before the redo (the redo
    /// of a tag, a file action) renames it: to the tagged name, or to one between when only some
    /// of the tags were saved. The redo renames it from there, and moves on.
    #[test]
    fn a_redo_after_the_clip_was_saved_again_moves_on() {
        for saved_as in ["t.u.a.mp4", "t.a.mp4"] {
            let (dir_path, mut directory, cmd, id) =
                rename_fixture("saved-again", "a.mp4", "t.u.a.mp4");
            let (before, after) = (dir_path.join("a.mp4"), dir_path.join("t.u.a.mp4"));
            write(&after, "clip");
            let mut tag_list = TagList::new(FakeAppStorage::new(), FileSnapshot::default());
            let mut history = History::new(50);
            history.push(Box::new(cmd));
            let mut ctx = UndoContext {
                directory: &mut directory,
                tag_list: &mut tag_list,
            };
            history.undo(&mut ctx).expect("undo");
            assert!(before.exists(), "renamed back");

            let saved = dir_path.join(saved_as);
            std::fs::rename(&before, &saved).expect("the save's rename");
            ctx.directory
                .rename_file(id, &saved, &FileSnapshot::parse(saved_as));

            history.redo(&mut ctx).expect("redo");
            assert!(after.exists() && !before.exists(), "from {saved_as}");
            assert!(!history.can_redo() && history.can_undo());
            history.undo(&mut ctx).expect("undo again");
            assert!(before.exists());
        }
    }

    /// #733: the save of the move was refused (another program held the clip), so it renamed
    /// nothing. The clip was saved under its tag since (the tag was undone and redone): the redo
    /// of the move, and its undo after that, leave the clip under that name.
    #[test]
    fn a_move_whose_save_was_refused_never_renames_the_clip() {
        let (dir_path, mut directory, cmd, id) = rename_fixture("refused-move", "a.mp4", "a.mp4");
        let (plain, tagged) = (dir_path.join("a.mp4"), dir_path.join("pick.a.mp4"));
        write(&plain, "clip");
        let mut tag_list = TagList::new(FakeAppStorage::new(), FileSnapshot::default());
        let mut history = History::new(50);
        history.push(Box::new(cmd));
        let mut ctx = UndoContext {
            directory: &mut directory,
            tag_list: &mut tag_list,
        };
        history.undo(&mut ctx).expect("undo");

        std::fs::rename(&plain, &tagged).expect("the save's rename");
        ctx.directory
            .rename_file(id, &tagged, &FileSnapshot::parse("pick.a.mp4"));

        for step in ["redo", "undo", "redo again"] {
            if step == "undo" {
                history.undo(&mut ctx).expect(step);
            } else {
                history.redo_leaves(id, &FileSnapshot::parse("pick.a.mp4"));
                history.redo(&mut ctx).expect(step);
            }
            assert!(tagged.exists() && !plain.exists(), "{step}: on disk");
            let file = ctx.directory.file_by_id(id).expect("in the list");
            assert_eq!(file.file_path(), tagged, "{step}: in the list");
            assert_eq!(file.snapshot().tags(), ["pick"], "{step}: its tag");
        }
    }

    /// #742: a save since the move gave the clip another name than the move recorded, and the
    /// step was never redone. A move that renamed it renames it back from there; one that renamed
    /// nothing leaves it that name. The list has the name on disk, with the edits of the move.
    #[test]
    fn the_first_undo_of_a_move_goes_by_the_name_the_clip_has_now() {
        for (recorded, back) in [("a.mp4", "skip.a.mp4"), ("pick.a.mp4", "a.mp4")] {
            let (dir_path, mut directory, mut cmd, id) =
                rename_fixture("first-undo-name", "a.mp4", recorded);
            cmd.snapshot_before = FileSnapshot::parse(recorded);
            let (now, back) = (dir_path.join("skip.a.mp4"), dir_path.join(back));
            write(&now, "clip");
            let mut tag_list = TagList::new(FakeAppStorage::new(), FileSnapshot::default());
            let mut history = History::new(50);
            history.push(Box::new(cmd));
            let mut ctx = UndoContext {
                directory: &mut directory,
                tag_list: &mut tag_list,
            };
            ctx.directory
                .rename_file(id, &now, &FileSnapshot::parse("skip.a.mp4"));
            history.undo(&mut ctx).expect("undo");
            assert!(back.exists(), "{recorded}");
            assert!(now == back || !now.exists(), "{recorded}");
            let file = ctx.directory.file_by_id(id).expect("in the list");
            assert_eq!(file.file_path(), back, "{recorded}");
            assert_eq!(file.snapshot().tags(), FileSnapshot::parse(recorded).tags());
        }
    }

    /// #733: the save of the move could not write the in/out points (a read-only comment file).
    /// They were undone, redone and saved since: the redo of the move, and its undo after that,
    /// keep them in the clip's row, or the next save would take them off the disk.
    #[test]
    fn a_redone_move_keeps_the_points_saved_since() {
        for after in ["a.mp4", "pick.a.mp4"] {
            let (dir_path, mut directory, cmd, id) = rename_fixture("points-since", "a.mp4", after);
            let (before, after) = (dir_path.join("a.mp4"), dir_path.join(after));
            write(&after, "clip");
            let mut tag_list = TagList::new(FakeAppStorage::new(), FileSnapshot::default());
            let mut history = History::new(50);
            history.push(Box::new(cmd));
            let mut ctx = UndoContext {
                directory: &mut directory,
                tag_list: &mut tag_list,
            };
            history.undo(&mut ctx).expect("undo");

            std::fs::rename(&before, &after).expect("the save's rename");
            let mut saved = FileSnapshot::parse(&after.file_name().unwrap().to_string_lossy());
            saved.set_segment_start(Some(1.0));
            ctx.directory.rename_file(id, &after, &saved);

            history.redo_leaves(id, &saved);
            history.redo(&mut ctx).expect("redo");
            let file = ctx.directory.file_by_id(id).expect("in the list");
            assert_eq!(file.file_path(), after);
            assert_eq!(file.snapshot().segment_start(), Some(1.0), "{after:?}");
            history.undo(&mut ctx).expect("undo again");
            let file = ctx.directory.file_by_id(id).expect("in the list");
            assert_eq!(file.file_path(), before);
            assert_eq!(file.snapshot().segment_start(), Some(1.0), "{after:?}");
        }
    }

    /// #737: a tag whose own save was refused was undone, redone and saved, so the save after the
    /// redo of a later move gives the clip a name that move never recorded. Undoing the move
    /// again still renames the clip back, and its row keeps that tag for the next save.
    #[test]
    fn a_redone_move_is_undone_from_the_name_saved_since() {
        let (dir_path, mut directory, cmd, id) =
            rename_fixture("undo-after-redo", "a.mp4", "skip.a.mp4");
        let plain = dir_path.join("a.mp4");
        let (recorded, full) = (
            dir_path.join("skip.a.mp4"),
            dir_path.join("pick.skip.a.mp4"),
        );
        write(&recorded, "clip");
        let mut tag_list = TagList::new(FakeAppStorage::new(), FileSnapshot::default());
        let mut history = History::new(50);
        history.push(Box::new(cmd));
        let mut ctx = UndoContext {
            directory: &mut directory,
            tag_list: &mut tag_list,
        };
        history.undo(&mut ctx).expect("undo");

        for round in 0..2 {
            history.redo_leaves(id, &FileSnapshot::parse("pick.skip.a.mp4"));
            history.redo(&mut ctx).expect("redo");
            // The save of the clip left, which knows both tags.
            let file = ctx.directory.file_by_id(id).expect("in the list");
            std::fs::rename(file.file_path(), &full).expect("the save's rename");
            ctx.directory
                .rename_file(id, &full, &FileSnapshot::parse("pick.skip.a.mp4"));

            assert_eq!(history.undo_leaves_unsaved(ctx.directory), Some(id));
            history.undo(&mut ctx).expect("undo again");
            assert!(plain.exists() && !full.exists(), "round {round}");
            let file = ctx.directory.file_by_id(id).expect("in the list");
            assert_eq!(file.file_path(), plain);
            assert_eq!(file.snapshot().tags(), ["pick", "skip"], "round {round}");
        }
    }

    /// #737 (review): the save after the redo of a move could not write the clip's comment (its
    /// file is read-only). The undo gives back the comment the clip was left with, not what was
    /// read back from the disk; the edits of another open file are not taken.
    #[test]
    fn a_redone_move_gives_back_the_comment_its_save_could_not_write() {
        let (dir_path, mut directory, cmd, id) =
            rename_fixture("undo-lost-comment", "a.mp4", "pick.a.mp4");
        let after = dir_path.join("pick.a.mp4");
        write(&after, "clip");
        let mut edits = FileSnapshot::parse("pick.a.mp4");
        edits.set_comment("h".to_string());
        let other = File::from_path(dir_path.join("b.mp4"), SystemTime::UNIX_EPOCH);
        let mut tag_list = TagList::new(FakeAppStorage::new(), FileSnapshot::default());
        let mut history = History::new(50);
        history.push(Box::new(cmd));
        let mut ctx = UndoContext {
            directory: &mut directory,
            tag_list: &mut tag_list,
        };
        history.undo(&mut ctx).expect("undo");
        history.redo_leaves(id, &edits);
        history.redo_leaves(other.id(), &FileSnapshot::parse("b.mp4"));
        history.redo(&mut ctx).expect("redo");
        ctx.directory
            .rename_file(id, &after, &FileSnapshot::parse("pick.a.mp4"));
        history.undo(&mut ctx).expect("undo again");
        let file = ctx.directory.file_by_id(id).expect("in the list");
        assert_eq!(file.snapshot().comment(), "h");
        assert_eq!(file.snapshot().tags(), ["pick"]);
    }

    /// #526: undo of a rename back to a longer name that a frame taken since would not fit is
    /// refused, changing nothing, instead of leaving the frame behind under the short name.
    #[cfg(unix)]
    #[test]
    fn undo_of_a_rename_refuses_to_leave_a_frame_behind() {
        let long = format!("{}.pick.mov", "Б".repeat(113));
        let short = format!("{}.mov", "Б".repeat(113));
        let (dir_path, mut directory, cmd, _) = rename_fixture("undo-too-long", &long, &short);
        write(&dir_path.join(&short), "clip");
        let frame = dir_path.join(format!("{short}.snap.00-00-05-000.jpg"));
        write(&frame, "jpeg");
        let mut tag_list = TagList::new(FakeAppStorage::new(), FileSnapshot::default());
        let mut history = History::new(50);
        history.push(Box::new(cmd));

        let mut ctx = UndoContext {
            directory: &mut directory,
            tag_list: &mut tag_list,
        };
        let err = history.undo(&mut ctx).expect_err("must refuse");
        assert!(
            matches!(err, crate::undo::UndoError::NameTooLong(_)),
            "{err}"
        );
        assert!(dir_path.join(&short).exists(), "not renamed");
        assert!(frame.exists(), "the frame stays with it");
    }

    #[test]
    fn undo_of_a_rename_refuses_to_overwrite_another_clip() {
        let (dir_path, mut directory, cmd, _) =
            rename_fixture("undo-clobber", "foo.mp4", "foo.GOAT.mp4");
        write(&dir_path.join("foo.GOAT.mp4"), "clip A");
        // Clip B was renamed onto the name clip A left free.
        write(&dir_path.join("foo.mp4"), "clip B");
        let mut tag_list = TagList::new(FakeAppStorage::new(), FileSnapshot::default());
        let mut history = History::new(50);
        history.push(Box::new(cmd));

        let mut ctx = UndoContext {
            directory: &mut directory,
            tag_list: &mut tag_list,
        };
        let err = history.undo(&mut ctx).expect_err("must refuse");
        assert!(matches!(err, crate::undo::UndoError::NameTaken(_)), "{err}");
        assert_eq!(
            std::fs::read_to_string(dir_path.join("foo.mp4")).unwrap(),
            "clip B"
        );
        assert_eq!(
            std::fs::read_to_string(dir_path.join("foo.GOAT.mp4")).unwrap(),
            "clip A"
        );
        // The refused step is not lost: it can be tried again, and nothing moved to redo.
        assert!(history.can_undo());
        assert!(!history.can_redo());
    }

    #[test]
    fn a_refused_undo_works_once_the_name_is_free() {
        let (dir_path, mut directory, cmd, _) =
            rename_fixture("undo-retry", "foo.mp4", "foo.GOAT.mp4");
        write(&dir_path.join("foo.GOAT.mp4"), "clip A");
        write(&dir_path.join("foo.mp4"), "clip B");
        let mut tag_list = TagList::new(FakeAppStorage::new(), FileSnapshot::default());
        let mut history = History::new(50);
        history.push(Box::new(cmd));
        let mut ctx = UndoContext {
            directory: &mut directory,
            tag_list: &mut tag_list,
        };
        assert!(history.undo(&mut ctx).is_err());
        std::fs::remove_file(dir_path.join("foo.mp4")).unwrap();
        history.undo(&mut ctx).expect("name is free now");
        assert_eq!(
            std::fs::read_to_string(dir_path.join("foo.mp4")).unwrap(),
            "clip A"
        );
        assert!(history.can_redo());
    }

    #[test]
    fn redo_of_a_rename_refuses_to_overwrite_another_clip() {
        let (dir_path, mut directory, cmd, _) =
            rename_fixture("redo-clobber", "foo.mp4", "foo.GOAT.mp4");
        write(&dir_path.join("foo.mp4"), "clip A");
        // Something else took the name the redo would give clip A.
        write(&dir_path.join("foo.GOAT.mp4"), "clip C");
        let mut tag_list = TagList::new(FakeAppStorage::new(), FileSnapshot::default());
        let mut history = History::new(50);
        history.push(Box::new(cmd));
        let mut ctx = UndoContext {
            directory: &mut directory,
            tag_list: &mut tag_list,
        };
        // Put the command on the redo stack without touching the files: undo needs the
        // renamed file's name free, so move clip C away for that step and back.
        std::fs::rename(dir_path.join("foo.GOAT.mp4"), dir_path.join("c.tmp")).unwrap();
        std::fs::rename(dir_path.join("foo.mp4"), dir_path.join("foo.GOAT.mp4")).unwrap();
        history.undo(&mut ctx).expect("undo");
        write(&dir_path.join("foo.GOAT.mp4"), "clip C");

        let err = history.redo(&mut ctx).expect_err("must refuse");
        assert!(matches!(err, crate::undo::UndoError::NameTaken(_)), "{err}");
        assert_eq!(
            std::fs::read_to_string(dir_path.join("foo.GOAT.mp4")).unwrap(),
            "clip C"
        );
        assert_eq!(
            std::fs::read_to_string(dir_path.join("foo.mp4")).unwrap(),
            "clip A"
        );
        assert!(history.can_redo());
    }

    #[test]
    fn undo_and_redo_of_a_rename_move_the_comment_along() {
        let (dir_path, mut directory, cmd, _) =
            rename_fixture("comment-moves", "foo.mp4", "foo.GOAT.mp4");
        let (before, after) = (dir_path.join("foo.mp4"), dir_path.join("foo.GOAT.mp4"));
        write(&after, "clip A");
        crate::comment::save_comment(&after, "nice take");
        let mut tag_list = TagList::new(FakeAppStorage::new(), FileSnapshot::default());
        let mut history = History::new(50);
        history.push(Box::new(cmd));
        let mut ctx = UndoContext {
            directory: &mut directory,
            tag_list: &mut tag_list,
        };

        history.undo(&mut ctx).expect("undo");
        assert_eq!(crate::comment::load_comment(&before), "nice take");
        assert!(!crate::comment::comment_path(&after).exists());

        history.redo(&mut ctx).expect("redo");
        assert_eq!(crate::comment::load_comment(&after), "nice take");
        assert!(!crate::comment::comment_path(&before).exists());
    }

    #[test]
    fn undo_refuses_when_the_comment_name_is_taken() {
        let (dir_path, mut directory, cmd, _) =
            rename_fixture("comment-taken", "foo.mp4", "foo.GOAT.mp4");
        let (before, after) = (dir_path.join("foo.mp4"), dir_path.join("foo.GOAT.mp4"));
        write(&after, "clip A");
        crate::comment::save_comment(&after, "comment of A");
        // No clip is called foo.mp4, but a comment is left under its name.
        crate::comment::save_comment(&before, "stray comment");
        let mut tag_list = TagList::new(FakeAppStorage::new(), FileSnapshot::default());
        let mut history = History::new(50);
        history.push(Box::new(cmd));
        let mut ctx = UndoContext {
            directory: &mut directory,
            tag_list: &mut tag_list,
        };

        let err = history.undo(&mut ctx).expect_err("must refuse");
        assert!(matches!(err, crate::undo::UndoError::NameTaken(_)), "{err}");
        assert!(after.exists(), "the clip stays where it was");
        assert_eq!(crate::comment::load_comment(&before), "stray comment");
        assert_eq!(crate::comment::load_comment(&after), "comment of A");
    }

    #[test]
    fn undo_and_redo_of_a_rename_move_every_sidecar_the_save_moves() {
        let (dir_path, mut directory, cmd, _) =
            rename_fixture("all-sidecars", "foo.mp4", "foo.GOAT.mp4");
        let (before, after) = (dir_path.join("foo.mp4"), dir_path.join("foo.GOAT.mp4"));
        write(&after, "clip A");
        crate::comment::save_comment(&after, "nice take");
        let sidecars = |video: &std::path::Path| {
            let mut all = crate::subtitles::subtitle_candidates(video);
            all.push(crate::subtitles::transcript_path(video));
            all.push(crate::description::path(video));
            all
        };
        for p in sidecars(&after) {
            write(&p, "sidecar");
        }
        let snap = |clip: &str| dir_path.join(format!("{clip}.snap.00-00-10-936.jpg"));
        write(&snap("foo.GOAT.mp4"), "jpg");
        // Another clip whose name starts with this one keeps its screenshot.
        let other = snap("foo.GOAT.mp4.bak");
        write(&other, "other");
        let mut tag_list = TagList::new(FakeAppStorage::new(), FileSnapshot::default());
        let mut history = History::new(50);
        history.push(Box::new(cmd));
        let mut ctx = UndoContext {
            directory: &mut directory,
            tag_list: &mut tag_list,
        };

        history.undo(&mut ctx).expect("undo");
        assert!(before.exists() && !after.exists());
        assert!(crate::comment::comment_path(&before).exists());
        for (old, new) in sidecars(&after).iter().zip(sidecars(&before).iter()) {
            assert!(new.exists() && !old.exists(), "{old:?} -> {new:?}");
        }
        assert!(snap("foo.mp4").exists() && !snap("foo.GOAT.mp4").exists());
        assert!(other.exists());

        history.redo(&mut ctx).expect("redo");
        assert!(after.exists() && !before.exists());
        assert!(crate::comment::comment_path(&after).exists());
        for (old, new) in sidecars(&before).iter().zip(sidecars(&after).iter()) {
            assert!(new.exists() && !old.exists(), "{old:?} -> {new:?}");
        }
        assert!(snap("foo.GOAT.mp4").exists() && !snap("foo.mp4").exists());
        assert!(other.exists());
    }

    #[test]
    fn undo_refuses_when_a_screenshot_name_is_taken() {
        let (dir_path, mut directory, cmd, _) =
            rename_fixture("snap-taken", "foo.mp4", "foo.GOAT.mp4");
        let after = dir_path.join("foo.GOAT.mp4");
        write(&after, "clip A");
        let snap = |clip: &str| dir_path.join(format!("{clip}.snap.00-00-01-000.jpg"));
        write(&snap("foo.GOAT.mp4"), "A");
        write(&snap("foo.mp4"), "stray");
        let mut tag_list = TagList::new(FakeAppStorage::new(), FileSnapshot::default());
        let mut history = History::new(50);
        history.push(Box::new(cmd));
        let mut ctx = UndoContext {
            directory: &mut directory,
            tag_list: &mut tag_list,
        };
        let err = history.undo(&mut ctx).expect_err("must refuse");
        assert!(matches!(err, crate::undo::UndoError::NameTaken(_)), "{err}");
        assert!(after.exists());
        assert_eq!(std::fs::read(snap("foo.mp4")).unwrap(), b"stray");
        assert_eq!(std::fs::read(snap("foo.GOAT.mp4")).unwrap(), b"A");
    }

    #[test]
    fn a_rename_of_a_clip_without_screenshots_moves_nothing_else() {
        let (dir_path, mut directory, cmd, _) =
            rename_fixture("no-snaps", "foo.mp4", "foo.GOAT.mp4");
        write(&dir_path.join("foo.GOAT.mp4"), "clip A");
        let mut tag_list = TagList::new(FakeAppStorage::new(), FileSnapshot::default());
        let mut history = History::new(50);
        history.push(Box::new(cmd));
        let mut ctx = UndoContext {
            directory: &mut directory,
            tag_list: &mut tag_list,
        };
        history.undo(&mut ctx).expect("undo");
        assert!(dir_path.join("foo.mp4").exists());
    }
}
