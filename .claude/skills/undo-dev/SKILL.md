---
name: undo-dev
description: >
  Undo/redo implementation guide for frename. Use when: implementing the undo infrastructure
  in frename-core, adding a new undoable command, wiring Ctrl+Z/Ctrl+Y in the UI, or
  understanding how History, UndoContext, and commands interact.
disable-model-invocation: false
---

# Undo / Redo Implementation Guide — frename

## WHEN to use this skill
- Implementing or modifying anything in `crates/frename-core/src/undo/`
- Adding a new undoable command (`NavigateFileCommand`, `ReorderTagCommand`, future commands)
- Wiring `Message::Undo` / `Message::Redo` in `FolderWorkspace`
- Debugging undo/redo behavior

Read `UNDO_DESIGN.md` first for rationale, decisions, and data-flow diagrams.

---

## Module layout

```
crates/frename-core/src/undo/
  mod.rs              // pub use all public types
  traits.rs           // Undoable, CommandSink
  history.rs          // History
  context.rs          // UndoContext<'a, S>
  error.rs            // UndoError
  commands/
    mod.rs            // pub use NavigateFileCommand, ReorderTagCommand
    navigate_file.rs
    reorder_tag.rs
  wrappers/
    mod.rs            // (empty initially; Option C wrappers go here)
```

Add `pub mod undo;` to `crates/frename-core/src/lib.rs` and re-export:
`History`, `UndoContext`, `UndoError`, `NavigateFileCommand`, `ReorderTagCommand`.

---

## Core type definitions (reference)

```rust
// traits.rs
pub trait Undoable: Send {
    fn undo(&mut self, ctx: &mut UndoContext<impl AppStateStore + Clone>) -> Result<(), UndoError>;
    fn redo(&mut self, ctx: &mut UndoContext<impl AppStateStore + Clone>) -> Result<(), UndoError>;
}

pub trait CommandSink {
    fn push(&mut self, cmd: Box<dyn Undoable>);
}

// context.rs
pub struct UndoContext<'a, S> {
    pub directory: &'a mut Directory<S>,
    pub tag_list:  &'a mut TagList<S>,
}

// history.rs — peek-then-commit: run command first, then move between stacks on Ok
pub struct History { undo_stack: Vec<Box<dyn Undoable>>, redo_stack: Vec<Box<dyn Undoable>>, max_depth: usize }
impl History {
    pub fn push(&mut self, cmd: Box<dyn Undoable>);      // clears redo stack
    pub fn undo<S: ...>(&mut self, ctx: &mut UndoContext<S>) -> Result<(), UndoError>;
    pub fn redo<S: ...>(&mut self, ctx: &mut UndoContext<S>) -> Result<(), UndoError>;
    pub fn can_undo(&self) -> bool;
    pub fn can_redo(&self) -> bool;
    pub fn mark(&self) -> Mark;                          // where a step recorded later goes
    pub fn push_at_mark(&mut self, mark: Mark, cmd: Box<dyn Undoable>); // under steps pushed since
    pub fn clear(&mut self);                             // empties both stacks, keeps marks valid
}
```

A step whose data is only known later uses `mark` / `push_at_mark`, never a plain `push`: the move
to another clip is recorded when the clip left has been saved (after its video closed), but steps
made on the new clip meanwhile must stay above it (#487). Empty the history with `clear`, not a new
`History`, or a mark still waiting would count from zero (#490).

---

## Initial commands

### `NavigateFileCommand`  (`commands/navigate_file.rs`)

```rust
pub struct NavigateFileCommand {
    pub from_index:      usize,
    pub to_index:        usize,
    pub path_before:     PathBuf,
    pub path_after:      PathBuf,
    pub snapshot_before: FileSnapshot,
    pub snapshot_after:  FileSnapshot,
}
```

**`undo`:**
1. `std::fs::rename(&self.path_after, &self.path_before)?` — restore file name on disk.
2. `ctx.directory.update_file(&self.path_before, &self.snapshot_before)` — sync in-memory.
3. `ctx.directory.select_index(self.from_index).ok_or(UndoError::IndexOutOfRange(self.from_index))?`

The sketch above is the original shape. A save since the move can have given the clip another name
than the one recorded (a tag undone or redone and saved, a refused save), so the undo renames from
the name in the clip's row, not from `path_after`, and a move that renamed nothing leaves the clip
that name (#737, #742). The edits it gives back are `snapshot_before`, which the app renews just
before each redo (`History::redo_leaves`) with the edits the clip is left with. Do not read them
from the row: it holds only what the save managed to write. `undo_leaves_unsaved` compares
the two, except the in/out points: whether the last save wrote those is `points_not_written`.

**`redo`:** renames to `path_after` from the name the clip has now, not from `path_before`: a save
since the undo may have renamed it (#723). With nothing to rename it leaves the clip's row in the
file list alone: that save may have written what the move's save could not (#733). Then it selects
the file moved to.

A move whose save renamed nothing (`path_before == path_after`: no change of the name, or the save
was refused) renames nothing in either direction. Do not copy the clip's row in the redo: the save
that follows keeps it current and may not have run yet.

**Where to push (binary: `FolderWorkspace::apply_file_updated`):** the sketch below is the
original shape. Today the move takes `history.mark()` when it happens (`apply_file_opened`, kept in
`navigation_targets`) and `apply_file_updated` records it with `push_at_mark`; Undo and Redo do
nothing while `navigation_targets` is not empty. Several saves of a clip can wait for its video: a
move is recorded from its own one, not from one that waited before it (`saves_before`, #740).
```rust
fn apply_file_updated(&mut self, path: PathBuf, snapshot: FileSnapshot, from_index: Option<usize>) -> Task<Message> {
    let (saved, snapshot_after) = snapshot.save_and_reparse(&path);
    let path_after = saved.path;
    if let Some(dir) = self.directory.as_mut() {
        dir.update_file(&path_after, &snapshot_after);
        if let (Some(fi), Some(ti)) = (from_index, dir.selected_index()) {
            self.history.push(Box::new(NavigateFileCommand {
                from_index: fi, to_index: ti,
                path_before: path.clone(), path_after: path_after.clone(),
                snapshot_before: snapshot.clone(), snapshot_after: snapshot_after.clone(),
            }));
        }
    }
    Task::none()
}
```

**Required change to `pending_file_updated`:**
```rust
// Before
pending_file_updated: Option<(PathBuf, FileSnapshot)>,
// After
pending_file_updated: Option<(PathBuf, FileSnapshot, Option<usize>)>,
```

Capture `from_index = self.directory.as_ref().and_then(|d| d.selected_index())` in
`select_next()`, `select_previous()`, and `select_file_at()` **before** advancing.

### Marker commands (`commands/marker.rs`)

They find their marker by its GUID. A marker kept in the comment has none there, so
`FileWorkspace::set_file` gives it back with `keep_marker_ids` when the clip is opened again (#745).

Markers a clip's video held when it was left may have moved into the comment since. An undone move gives
them back from `snapshot_before.markers()`, so a step must keep them, a refused save's too (#747).

### `ReorderTagCommand`  (`commands/reorder_tag.rs`)

```rust
pub struct ReorderTagCommand {
    pub moved_id:   TagId,
    pub from_index: usize,
    pub to_index:   usize,
}
```

**`undo`:** `ctx.tag_list.reorder_tag_to_index(self.moved_id, self.from_index)`
**`redo`:** `ctx.tag_list.reorder_tag_to_index(self.moved_id, self.to_index)`

With the order locked both save the grid's order. Unlike the other tag-list steps, a refused save does
not fail the step: the tag moves in the list, as in a drag, and the app says so (`moves_a_tag`,
`TagList::order_refused`, #755). A refusal would block the steps under it, a refused drag's own undo too.

**Where to push (binary: `FolderWorkspace::handle_file_name_panel`, `DragEnded` branch):**
```rust
if let (Some(did), Some(idx)) = (dragged_id, drop_index) {
    let from_index = self.file_workspace.tag_list().checked_index_of(did);
    self.file_workspace.reorder_tag_to_index(did, idx);
    if let Some(fi) = from_index {
        self.history.push(Box::new(ReorderTagCommand {
            moved_id: did, from_index: fi, to_index: idx,
        }));
    }
}
```

`TagList::checked_index_of(id) -> Option<usize>` must exist (add if missing — returns position in `selected_tag_ids`).

---

## Binary wiring

### Fields to add to `FolderWorkspace`

```rust
history: History,
```

### New method to add to `FileWorkspace<S>`

```rust
pub fn tag_list_mut(&mut self) -> &mut TagList<S> { &mut self.tag_list }
```

### New messages (in `folder_workspace::messages.rs`)

```rust
Undo,
Redo,
```

### Keyboard bindings (in `src/app/` subscription)

```rust
// Ctrl+Z → Undo,  Ctrl+Y or Ctrl+Shift+Z → Redo
// Add alongside the existing PageUp/PageDown bindings
```

### Handler pattern

```rust
Message::Undo => {
    if !self.history.can_undo() { return Task::none(); }
    let Some(dir) = self.directory.as_mut() else { return Task::none(); };
    let tl = self.file_workspace.tag_list_mut();
    let mut ctx = UndoContext { directory: dir, tag_list: tl };
    match self.history.undo(&mut ctx) {
        Ok(()) => self.refresh_after_undo_redo(),
        Err(e) => { log::warn!("Undo failed: {}", e); Task::done(Message::ReportError(e.to_string())) }
    }
}
// Message::Redo: symmetric
```

### Post-undo/redo refresh

```rust
fn refresh_after_undo_redo(&self) -> Task<Message> {
    // Re-open the now-selected file — handles both navigate undo (different file)
    // and reorder undo (same file; file_workspace.set_file re-reads tag order from core).
    let file = self.directory.as_ref().and_then(|d| d.selected_file()).cloned();
    match file {
        Some(f) => Task::done(Message::FileOpened(f)),
        None    => Task::none(),
    }
}
```

---

## Failure handling

- `Undoable::undo/redo` returns `Result<(), UndoError>`.
- `History` leaves stacks unchanged on `Err` (peek-then-commit).
- Binary: emit `Message::ReportError(e.to_string())`, call `log::warn!`, skip UI refresh.

---

## Unit test pattern

Use `FakeAppStorage` in `frename-core` tests:

```rust
#[test]
fn undo_reorder_tag() {
    let store = FakeAppStorage::new();
    let snapshot = snapshot_with_tags(&["A", "B", "C"]);
    let mut tag_list = TagList::new(store.clone(), snapshot);
    let id_b = tag_list.find_by_name("B").unwrap().id();

    let fi = tag_list.checked_index_of(id_b).unwrap(); // 1
    tag_list.reorder_tag_to_index(id_b, 2);

    let mut history = History::new(50);
    history.push(Box::new(ReorderTagCommand { moved_id: id_b, from_index: fi, to_index: 2 }));

    let mut dir = Directory::new_empty(store);
    let mut ctx = UndoContext { directory: &mut dir, tag_list: &mut tag_list };
    history.undo(&mut ctx).unwrap();
    assert_eq!(tag_list.checked_index_of(id_b).unwrap(), 1); // back to B

    history.redo(&mut ctx).unwrap();
    assert_eq!(tag_list.checked_index_of(id_b).unwrap(), 2); // C, B, A
}
```

---

## Adding a new command (checklist)

1. [ ] Create `undo/commands/<name>.rs` with `pub struct <Name>Command { ... }`
2. [ ] Implement `Undoable` (both `undo` and `redo`)
3. [ ] `undo/commands/mod.rs`: `pub mod <name>; pub use <name>::<Name>Command;`
4. [ ] Push `Box::new(<Name>Command { ... })` at the right handler in the binary
5. [ ] Add `pub use` in `undo/mod.rs` and `lib.rs` if the app needs it directly
6. [ ] Write unit test: do → push → undo → assert; redo → assert

## Adding a new undoable core class (checklist)

1. [ ] Core type stays clean — no undo in its API
2. [ ] Create `undo/wrappers/<name>.rs`: `pub struct UndoableXxx<S, H: CommandSink> { inner: Xxx<S>, sink: H }`
3. [ ] Mutating methods: capture before-state → call `self.inner.method(...)` → push command → return same value
4. [ ] Read-only methods: delegate to `self.inner`
5. [ ] Add command types in `undo/commands/` for each undoable operation
6. [ ] App holds `UndoableXxx` instead of `Xxx`; call sites unchanged
