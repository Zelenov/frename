# frename guide

Everything frename does, in detail: how to install it, a session from start to end, every
keyboard shortcut, each feature, and where frename keeps your data. The [README](../README.md) is
the short overview.

## Install

**Windows 10 or 11 (64-bit):** download
[frename-win-Setup.exe](https://github.com/Zelenov/frename/releases/latest/download/frename-win-Setup.exe)
and run it. It installs without questions and starts frename. Video playback is built in, so you
don't need to install anything else. Windows may warn about an unknown publisher the first time.
If it does, click **More info**, then **Run anyway**. frename keeps its settings in
`%LocalAppData%\frename`. Uninstalling removes them, but your tags and comments stay with your
files.

If you prefer not to install, use the Windows zip from the
[latest release](https://github.com/Zelenov/frename/releases/latest). Right-click it, open
**Properties**, tick **Unblock**, unzip it anywhere and run `frename.exe`. The zip keeps its
settings in its own folder and updates itself too.

If you used the zip of version 0.66 or older, the new frename looks for its folder in Downloads,
Desktop and Documents on the first start and offers to import your settings and recent folders.
If the folder was somewhere else, use **Settings → Updates → Import from an old frename
folder…**. After that you can delete the old folder, and uninstall GStreamer if you installed it
only for frename.

**Linux (64-bit Intel/AMD, Ubuntu 24.04, Linux Mint 22, Fedora 40, Debian 13 or newer):** download
the `.AppImage` from the [latest release](https://github.com/Zelenov/frename/releases/latest), make
it executable with `chmod +x frename-*.AppImage`, and run it. Video playback is built in, so you
don't need to install anything else; only mts, m2ts, ts, mpg and flv clips do not play on Linux yet. If
it says FUSE is missing, run it with `--appimage-extract-and-run`. frename keeps its settings in `~/.local/share/frename`.

The interface is in 12 languages; [Settings](#settings) → Interface lists them.

## What frename does

- **Tag clips in seconds.** Click a tag, or move through the tag grid with the arrow keys and press
  `Shift+Space`. Copy one clip's tags to the next with `Ctrl+C` and `Ctrl+V`. The tags become part
  of the file name, so your file manager, your editing app and your backup tools all see them.
- **Mark the moments that matter.** Press `F2` to drop a marker and name it, hold `F2` to mark a
  range, and press `[` and `]` to set the usable part of the clip. Premiere Pro shows the markers on
  the clip, with their names, lengths and colors, and turns the in and out points into a subclip.
  Describe with AI can suggest in and out points: its AI pill sets them in one click, rounded to
  whole seconds. Copy the markers as text, or export them to a `.txt` file, from the marker list.
- **Write a comment for each clip.** By default the comment is saved inside the video, where
  Premiere Pro shows it in the Description column and finds it by search.
- **Let AI describe your footage.** Describe with AI writes a short summary of each clip and marks
  what happens when, even in clips with no speech. It can also suggest an in and out point and
  name a single marker, or every unnamed marker in one click. You use your own Anthropic,
  OpenAI or Google API key (Claude, ChatGPT or Gemini), each with a Get a key button in Settings;
  Haiku costs about $10 per 1,000 one-minute clips. One
  button in the corner of the comment box describes the clip you have open, with no batch panel, and
  waits its turn behind a running job; press it again while it waits to take it back. Notes for
  the AI, kept per folder, tell it what only you know: who is who, what to mark, which tags to suggest.
- **Prepare a whole folder in one run.** Prepare clips makes the subtitles, then the description (with its markers, comment and tag
  suggestions), of every clip you check, under a spending cap you set, skips what is already done so a stopped
  run is resumed by running it again, and then groups clips that look like the same shot.
- **Get subtitles from speech.** Generate subtitles sends the audio to Soniox, a paid
  speech-to-text service, and saves an `.srt` file, a Premiere Pro transcript, or both next to
  the video. It also saves a `.capt` file next to the video: the whole transcript with the
  speakers and the time of every word, which the player shows as the clip's subtitles. A button
  in the corner of the comment box does it for the clip you have open.
- **Find any clip later.** Search the list by name, tag or comment, and filter it to untagged clips
  or clips with subtitles, comments or markers.
- **Work on many clips at once.** Batch mode runs one action on all the clips you check, for
  example rotating them, moving comments between the video and text files, or turning comment
  lines into markers, or writing each clip's markers to a text file. A long action runs in the
  background while you keep working; click the strip above the toolbar under the file list to see
  its progress or cancel it.
- **Never lose your work.** `Ctrl+Z` undoes almost everything, and a crash or a power cut does
  not cost you your work on the open clip (see [Undo](#undo) and
  [Recovery after a crash](#recovery-after-a-crash)). A line under the file name says "All
  changes saved", or that they wait in the recovery file until you leave the clip.

![The frename window, with labels for each part](frename-screenshot.jpg)

The window has three columns. On the left is the video player with the subtitle and marker lists.
In the middle is the list of files in the folder. On the right are the tag search, your starred
tags, all the folder's tags, the new file name (drag its tags to reorder them) and the clip's
comment.

To find a moment in a long clip by its words, press `Ctrl+F` over the video: the subtitle list and
the marker list narrow to what matches, and `Enter` jumps from match to match.

I made frename after a trip to Africa, when I came home with 2,000 clips named `MVI_0001.MP4` to
`MVI_2000.MP4`. With frename I watched and tagged every clip in a few seconds each, so the project
was already organized when I opened Premiere.

## How a session goes

1. Open a folder with the **Open a folder** button under the file list, or drag a folder onto the
   window. The installed Windows version also adds "Open in frename" to the right-click menu of
   folders in Explorer. The arrow next to the button (or `Ctrl+R`) lists the last ten folders
   you worked in, each with the clip you had open, and so does the empty start screen.
2. The first clip starts playing.
3. Tag what you see.
4. Press `[` and `]` to mark the usable part, and `F2` at a moment you want to find again. Press
   `F2` again right away to name the marker, then `Enter`.
5. Type a comment for the clip, press `Esc` to leave the comment box, and press `PgDn` to go
   to the next clip. frename renames the clip you left and saves its markers.
6. On Windows, drag finished clips from the list into Premiere Pro.

[Opening folders and resuming](#opening-folders-and-resuming) explains what dragging a clip
saves first, how frename resumes where you stopped, and more ways to open a folder or a clip.

## Keyboard shortcuts

### Files
| Key | Action |
|---|---|
| `PgDn` | Next file (renames the file you leave) |
| `PgUp` | Previous file (renames the file you leave) |
| `Ctrl+R` | Recent folders: `↑` `↓` walk the list, `Enter` opens the folder with its last clip, `Esc` closes it |
| Double-click a file | Rename it by hand: `Enter` renames, `Esc` cancels |
| `Ctrl+click` a file | Add it (and the open one) to a selection, or drop it if already selected |
| `Shift+click` a file | Select every file between it and the last `Ctrl`-clicked one |
| Right-click a file or the open file's name | Menu: show it in Explorer, copy its full path or its name (`Esc` or a click outside closes it) |
| `F11` | Show the open file in Explorer, with the file selected (Linux: in the file manager) |
| `Shift+F11` | Copy the open file's full path (`D:\footage\clip.mp4`) |
| `Ctrl+F11` | Copy the open file's name (`clip.mp4`) |
| `Escape` | Leaves a selection made with `Ctrl`/`Shift`+click (batch mode; a running action goes on); otherwise clears the file and tag searches |

### Tags
| Key | Action |
|---|---|
| `↑` `↓` `←` `→` | Move the selection in the tag grid (not in fullscreen) |
| `Shift+Space` | Tag or untag the file with the selected tag (not in fullscreen) |
| Any letter, `Backspace` | Type into the tag search (not in fullscreen) |
| `Enter` | Add the typed tag, or the selected unsaved (○) tag, to the folder's tags (not in fullscreen, nor on a tag your tag search hides) |
| `Delete` | Delete the selected tag from the folder's tags (not in fullscreen, nor a tag your tag search hides) |
| `Escape` | Clear the tag and file searches, or leave a `Ctrl`/`Shift`+click selection first if one is running (see Files above) |
| `Ctrl+C` | Copy the file's tags (and its new name to the clipboard) |
| `Ctrl+V` | Replace the file's tags with the copied ones |
| `Ctrl+Z` | Undo |
| `Ctrl+Y` or `Ctrl+Shift+Z` | Redo |
| Middle-click a chip in the file name | Untag the file |
| `F6` / `Shift+F6` | Add the tag Describe with AI suggests most, or every one it suggests |
| `Ctrl+F6` | Ask the AI to suggest tags for the open clip (a full description request, see [Describe with AI](#describe-with-ai)) |

### Video
| Key | Action |
|---|---|
| `Space` | Play / pause (or click the picture) |
| `F1` | Back 10 seconds |
| `F3` | Forward 10 seconds |
| `Alt+←` / `Alt+→` | One frame back / forward (pauses; hold to keep stepping) |
| Click the time | Type a time and press `Enter` to go there (`1:05`, `00:01:05.250`, `65.25`, or with frames `00:01:05:12`, `;` for drop-frame); `Esc` leaves |
| Right-click the time, `Ctrl+Shift+C` | Copy the playhead's timecode (`00:01:05.250`, or in the style Settings → Time display picks) |
| `Ctrl+Shift+V` | Go to the timecode on the clipboard |
| `Home` | Go to the start of the clip |
| `[` | Set the in point |
| `]` | Set the out point |
| `Ctrl+F` | Search the subtitle and marker lists over the video: `Enter` or the arrows beside the field: next match, `Shift+Enter` previous, `Esc` clears, then closes |
| `F2` | Add a marker; `F2` again within a second and a half, or on a marker, names it |
| Hold `F2` | Mark a range: from where you pressed to where you let go |
| `Shift+F2` | Delete the marker under the playhead |
| `Ctrl+F2` | Describe the marker under the playhead with AI |
| `Shift+F1` / `Shift+F3` | Jump to the previous / next marker |
| `Shift` + drag the progress bar | Snap to the nearest marker |
| `Alt` + drag the progress bar (paused) | Mark a range |
| `F12` | Save the current frame as a JPEG next to the video |
| `F5` | Fullscreen on / off (or double-click the picture): the video takes the whole monitor |
| `Ctrl+Alt+←` / `Ctrl+Alt+→` | Rotate the clip 90° left / right |
| `Escape` | Leave fullscreen |

### Settings window

| Key | Action |
|---|---|
| `Ctrl+Tab` / `Ctrl+Shift+Tab` | Next / previous page |
| `Tab` / `Shift+Tab` | Next / previous option on the page (a blue ring shows which) |
| `Space` | Check or pick the option with the ring, press its button, or step a list to its next choice |
| `Enter` | Press the button with the ring |
| `Escape` | Close Settings (while you remove or replace a key, Esc cancels that first) |

[When a text box has the cursor](#when-a-text-box-has-the-cursor) explains which keys a text box
takes while you type.

## Opening folders and resuming

Besides the **Open a folder** button and dragging a folder onto the window, the installed Windows
version adds "Open in frename" to the right-click menu of folders and videos in Explorer. On
Windows 11 it is under "Show more options". To start at one clip, right-click the **Open a
folder** button to pick the file, or drag the file onto the window. Its whole folder opens with
that clip selected.

**Recent folders.** The arrow next to the **Open a folder** button, or `Ctrl+R`, lists the last ten
folders you opened, newest first. Each shows the folder's name, the folder it is in, and when you
last used it (opening a clip in it counts). Click one (or walk the list with `↑` `↓` and press `Enter`) to open it with the
clip that was open there last time; `Esc` closes the list. `Ctrl+R` works even while a search box has the cursor, but not in fullscreen. The empty start
screen shows the same list; there `Ctrl+R` starts the `↑` `↓` walk on it. Every way of
opening a folder adds it: the button, dragging it onto the window, Explorer, the command line, and
the folder reopened at start. A folder that is gone, or on a drive that is not connected, is
greyed out and says "Not found". Click it and frename asks whether to remove it: it never does
that on its own, because the drive may come back. Point at a row and click the ✕ to remove one
folder, or choose **Clear list** to remove them all.

The next time you start frename, it reopens the last folder and clip. Opening any other folder
again, even after a restart, returns to the clip you last viewed in it. A clip you open again
continues two seconds before where you stopped watching, with a note that says so. Press `Home`
or click the note to start it over. A clip watched to the end starts over, at its in point if it
has one.

On Windows you can drag a clip from the list into Premiere Pro, Explorer or any other program.
frename saves the clip first, so it arrives under its new name with everything you marked.
Nothing is moved.

## When a text box has the cursor

While a text box (tag search, file search, comment, notes for the AI, a time, a field of batch mode) has the cursor, it takes the keys it needs:
arrows, `Delete`, `Space`, `Home` (except in a search field while the "Resumed at" note shows),
`Enter`, `Ctrl+C`, and in the comment box also `PageUp` / `PageDown`.
Press `Esc` first to give the keys back to the app. `F5` (fullscreen), `Ctrl+F` and `Ctrl+R` take
the cursor from the box too, so `Space` plays and pauses in fullscreen. `[` and `]` set in and out points, except while
you type in a marker's name. `Ctrl+Z` and `Ctrl+Y` do nothing while you type a comment, a file
name, a time or a field of batch mode; in the tag and file search they still undo and redo.
The F-keys always work, and so does `Ctrl+R` (except in fullscreen); so do `Ctrl+Alt+←` / `→`
except in the comment box, a time, a field of batch mode (the notes for the AI too) and a
marker's name.

## Recovery after a crash

Your unsaved work on the open clip (tags, comment, in/out points, markers) is also kept in a small
recovery file, a second after each change. If frename or the computer stops without closing it,
the next start applies that work, opens that clip and says so. If the clip changed meanwhile, or
cannot be written (read-only, in use or damaged), it is left alone: the message names the folder
(`recovery/kept`, next to the settings) with a readable copy of your work to retype from. Undo
history is not restored.

## Undo

Undo (`Ctrl+Z`) covers tagging, untagging, adding, deleting, starring and reordering tags,
pasting, in/out points, adding, deleting, coloring, resizing and naming markers, rotating a clip,
the comment (what you type before leaving the box is one step; setting an in/out point, a
marker or a tag while typing ends that step and starts a new one), a rename by hand (double-click),
Sync up, Sync down and the lock, and the rename when you leave a clip. The history is shared by
the whole folder, so after moving to another clip the first undo goes back to the clip you left
(a note says so) and the next one undoes its last change. While the clip you left is still being
saved (its video closing, usually a moment), `Ctrl+Z` and `Ctrl+Y` do nothing. If a step cannot
be done (the clip or one of its files, such as its subtitles, is open in another app or
read-only, the folder's `.frename` file cannot be written, or the clip was renamed, moved or
deleted outside frename), nothing changes and a note says why; the step stays first in line, so
fix that (or put the file back) to undo past it. A moved tag is the exception: with the order
locked it does move back when the `.frename` file cannot be written, and a note says that the
folder's order is not kept. In batch mode only markers and rotation are undone. It does not cover batch actions; opening
a folder or running a batch action clears the undo history.

---

## Tags

Each folder has its own tags, kept in a `.frename` file inside the folder. The file travels with the
footage.
A folder without one starts with a set for travel and documentary work: `pick`, `skip`, `review`,
`wide`, `close`, `drone`, `golden-hour`, `people`, `wildlife`, and more.

- **Star a tag** (☆) to keep it in the starred row above the grid.
- **Search:** type anything to filter the tags.
- **Add a tag:** type a new name and press `Enter`.
- **Unsaved tags:** a tag that is already in a file's name but not in the folder's tags shows as
  unsaved (○). Select it and press `Enter`, or click ○, to add it.
- **Order:** the order of tags in the tag panel is the order they get in file names. Drag chips in
  the file name to change it, or drop a chip on 🗑 to untag it. When the file's order differs from
  the panel's, 🔓↑ copies the file's order to the tag panel and 🔓↓ puts the file's tags in panel
  order. When they match, 🔒 keeps them in step: reordering one reorders the other. Click 🔒 to unlock (it
  shows 🔓) and again to lock.

---

## Markers, comments and in/out points

The progress bar shows what you have noted about a clip:

- **Markers:** `F2` or the pin button marks the moment under the playhead with a pin in the marker's color. The
  marker list button opens the
  marker list over the picture (in fullscreen too; it shares the place with the subtitle list, with a
  tab for each; an empty list has an Add button). Click a marker's row to name it, its dot to
  pick one of Premiere's colors, ✕ to delete it, and its time to jump there. Markers are saved inside the video when you leave the
  clip, and Premiere Pro shows them on the clip with their name, length and color after
  you import it (re-import a clip it already has: Premiere reads the markers once). Markers
  Premiere wrote are shown too and kept. If a clip is open in Premiere, or is still being copied,
  its markers may not save: the file gets a red warning sign in the list. When Premiere has closed
  the clip, or the copy is done, open the clip and leave it again to save them. Do that before you
  close frename or open another folder: after that, frename tries once more at its next start, and
  keeps what it cannot write in a readable copy (see
  [Recovery after a crash](#recovery-after-a-crash)).
  While the playhead is on a marker, its name becomes the pin's head; click it to rename the
  marker. Settings → Saving → Markers and ranges can keep them in the comment instead, one line each
  (`0:41–0:47 — Lion`): in frename they still work as markers. With comments in text files
  (`.comment.txt`), the lines are written as you edit (a file that cannot be written gets the red
  warning sign and frename tries again at your next change). With comments inside the video, they are written
  when you leave the clip (the recovery file holds them until then); a clip that cannot be written
  gets the red warning sign and writes its markers at the next save. Markers a comment line cannot hold as they
  are (two at the same moment, for example) stay in the video; a name with ` — ` or ` -- ` in it
  is written in quotes (`0:05 — "Take 3 -- nice light"`) and comes back whole. A clip whose
  markers are still inside the video shows them; changing one moves them all into the comment.
- **Ranges:** hold `F2` (or the pin button) while the clip plays to mark a stretch (`0:41–0:47 — Lion`); a
  band just above the bar shows it, and overlapping bands stack. Drag the handles at the ends of the current
  range to change it (`Shift` snaps), drag them together or `Alt`+click the band to make it a
  single moment again, and click a band to play just that stretch.
- **Describe a marker with AI:** ✨ on a marker's row, or `Ctrl+F2` on the marker under the playhead,
  names an unnamed marker and adds what happens at that moment to its comment, shown under its
  name, keeping your own name and comment. ⊗ stops it; it uses the Describe with AI settings and
  costs under a cent per marker with Haiku, a few cents with Opus.
- **Describe all unnamed markers:** **Describe N unnamed** at the top of the marker list describes
  every marker without a name in one click; its tooltip says what it costs, and with more than 10
  markers it asks first, naming the count and the price. Three go out at a time, the rest wait their turn; each
  answer is its own undo step, and a name you type while a marker waits is kept. ⊗ on a row stops
  that marker, **Stop all** stops every one. If a request fails, the rest are not sent.
- **Frames:** `Alt+←` / `Alt+→` (or the buttons next to play) step one frame back or forward and pause
  there; paused, the time shows milliseconds (`00:10.250`), and `F2` marks that exact frame.
  `F12` or 📷 saves the current frame as a JPEG next to the video
  (`clip.mp4.snap.00-01-05-250.jpg`) and shows `Frame saved`.
- **Rotation:** ↺ / ↻ (`Ctrl+Alt+←` / `→`) turn a clip shot sideways 90° at a time. Only the
  rotation flag inside the MP4/MOV changes, right away: the picture is not re-encoded. Premiere
  Pro shows the clip turned when it imports it. A clip Premiere imported before the turn keeps its
  old orientation until you clear its media cache (Media Cache ▸ Delete in its preferences) and import it
  again. Other formats cannot be turned. While you write a comment, notes for the AI, a time or a
  field of batch mode, the keys stay with the text. If `Ctrl+Alt+←` / `→` turns your whole
  screen, switch off the graphics driver's rotation hotkeys or use ↺ / ↻.
- **In and out points:** `[` and `]` mark the usable segment, highlighted on the progress bar.
  By default they are saved inside the video as a marker that Premiere Pro turns into a subclip.
  Settings can keep them in the comment instead, as a line after your own text
  (`In/Out: 00:01:05.250 – 00:02:10.000`), which the comment box does not show: change it with
  `[` and `]`.
- **Comments:** free text per clip. By default it is saved inside the video, where Premiere Pro
  shows it in the Description column and finds it by search. Settings can keep it in a
  `.comment.txt` next to the video instead. The file list shows the first line of each comment.
  While comments are inside the video, frename tags a clip you commented "Commented" (Settings can
  rename or turn off this tag); an AI description alone does not count. Drag the bar above the
  comment box to make it taller or shorter; ⛶ in its corner gives the comment the whole panel,
  and ⊡ brings the tags back.

Some formats, such as mkv, cannot hold comments, in/out points or markers inside them; for those,
frename keeps the comment, with the in/out line, in `.comment.txt` whatever Settings say, and the pin
button is off. mp4 and mov hold everything, except a fragmented mov (a recording option in OBS):
writing into one would make the video unreadable for other programs, so frename treats it like mkv.
To have markers in Premiere, record as mp4 or as a normal mov.

`.comment.txt` files and subtitles are renamed together with their video.

---

## Finding files

- **Search** the file list by name or by comment: type words, and a file is listed when each word
  is in its name (tags included) or in its comment (your text, the AI description, marker lines),
  in any case. A file found by its comment shows the matching line under its name with the words
  marked. While comments are still loading, those files match by name only, and a line says how
  many are left.
- **Filter** the list to files that are untagged, have subtitles, a comment or markers: the
  filter button at the right end of the search bar opens a menu (tick as many as you like;
  **Show all** clears them; `Esc` or a click outside closes it) and shows how many are
  on. A file with subtitles shows the subtitles
  icon, and a file with markers a pin and their number.
- The list shows only videos (mp4, mov, mts, mkv, avi, webm, and other common formats), oldest first.

## Subtitles

A `.srt` with the same name as the video (`clip.srt` for `clip.mp4`) is shown under the picture.
The CC button opens a list of every line; click a line to jump to it. In fullscreen the subtitles
are shown over the picture, and CC opens the list beside them there too. To make them bigger or
smaller, change **Subtitle size** in Settings → Interface.

A `.ass` or `.ssa` file (from Aegisub, Subtitle Edit, YouTube or ffmpeg) works the same way, as plain
text: styles, positions and effects are not drawn, only the words and their line breaks. The subtitles icon, the "has
subtitles" filter, renaming with the video and Describe with AI treat them like a `.srt`.

If a video has several subtitle files, `.capt` is shown first, then `.ass`, then `.ssa`, then a
Premiere transcript, then `.srt`. The header of the subtitle list then has one button per file
(`CAPT`, `ASS`, `SSA`, `Premiere`, `SRT`): click one to show that file instead, in the window and
in fullscreen, without moving the playhead. frename remembers the choice for that clip, also after
you rename it or restart. Describe with AI reads the file the clip shows. A file that is empty or
cannot be read is passed over for the next one, and its button is marked with a warning sign.

A Premiere Pro transcript next to the video (`clip.premiere.json`, which **Generate subtitles** can
write) is shown the same way. Its words are cut into lines by the setting of Settings → Subtitles
(a short line or a whole sentence), and when it names speakers each line that follows a change of
speaker starts with the name (`Anna: …`). A file that is not a Premiere transcript is ignored.

The `.capt` file that **Generate subtitles** saves next to the video (`clip.capt`) is shown the
same way, with the same lines and speaker names. It has the speakers' names and the time of every
word, so it comes first when a video has other subtitle files too. Italics and places on screen
are not drawn, only the words. The subtitles icon, the "has subtitles" filter, renaming with the
video and Describe with AI treat it like a `.srt`. A `.capt` file that cannot be read gives way to
the next file.

No subtitles yet? Check the videos in batch mode and run **Generate subtitles** (see below); it
writes `.srt` and the `.capt` file the player shows first, and skips a video that already has a
`.ass` or `.ssa` unless you tick **Replace existing subtitles**.

## Batch mode

![Batch mode](frename-screenshot-batch.jpg)

Click **Batch** (the switch at the top right of the window, next to Settings) to check files in the list (**All**, **Invert** and the number checked are under the list) and run one action on all of them, with progress
and Cancel. Each file then shows an icon for what happened to it (changed, nothing to change, not done). Drag a checked file to drag all checked
files (an unchecked one drags only itself). Esc leaves batch mode, the same as clicking **Single file** in the switch.
Batch mode opens with the action you last ran selected, and its own options (e.g. which way
in/out points move, or "Replace existing subtitles") as they were then, even across restarts.

**A running action does not stop your work.** While it runs you can close the batch panel (the
✕ in its corner, Esc, or **Single file** in the switch) and go on: open other clips, play them, tag,
rename, comment and mark them. A strip above the bar under the file list shows the action, how
far it is, what it cost so far and the clip in work; click it to see the panel and Cancel. Only
the clip the action is working on is held back: it closes while its turn lasts, cannot be opened
until it is done, and opens again by itself (the arrow keys of the list step over it). Opening
another folder, deleting or moving files, and Undo are off until the action ends; the keys and menu
items say so in a note over the video. Undo starts again from the end of the action: what you
changed meanwhile can no longer be undone.

**Select several clips without the button**: **Ctrl+click** a clip to add it (and the one open before it) to
the selection; Ctrl+click a selected clip to drop it. **Shift+click** a clip to select every clip
between it and the last one you clicked with Ctrl (or the open clip, if you have not Ctrl+clicked
yet), replacing the selection. Either turns on batch mode with exactly that selection checked, and
the clip you clicked stays the one shown in the player. A plain click still opens just that one
clip, as always.

Actions:

- move comments between the video and `.comment.txt` files;
- move in/out points between the comment and the video;
- turn comment lines that start with a time (`03:24 — Take 3 — nice light`, `0:41-0:47 — Lion`)
  into markers, or copy the markers into the comment as such lines. What follows the name after
  a second ` — ` or ` -- ` (not a plain ` - `) goes into the marker's comment, which Premiere
  shows and frename keeps but does not show. A name with ` — ` or ` -- ` in it is written in
  double quotes and read back whole. A marker's color is a word in brackets after the time
  (`0:41 [red] — Lion`; green, the default, has none). The moments of an AI description become white
  markers too (with their length) and stay in the description. One marker per moment: a comment
  line for a moment that already has a marker renames it. Running either of these actions on a
  clip with doubled markers repairs it and lists the clips it merged in (different names stay as
  `name — other name`, which reads back as a name and a comment). Markers made by other tools
  that Premiere would not recognise are left alone;
- rotate the videos 90° right or left or 180°, or reset them to no rotation (this also removes
  a turn a phone recorded);
- tag commented videos with "Commented" and untag the rest;
- put the tags in every name in tag panel order;
- add or remove the space after each tag, as set in Settings;
- read every file again (use this if the list looks out of date);
- describe each video with AI (see below);
- generate subtitles from the speech (see below);
- prepare many clips in one run: subtitles, then the description (see below).

### Describe with AI

**Describe with AI** writes what happens in each checked video, and when: a one-line summary,
the clip's stories and their beats, even for clips with no speech. A story is a stretch that tells
a story on its own and could be posted as a short video by itself; stories may overlap, and a fast
montage is one story. A clip that is one story gets none, and neither does a story that is the
suggested In and Out: the summary or the In and Out says it. The beats are points in time, at most
20 a clip: one per scene, subject or shot of a montage, each on the frame that makes the best
screenshot. frename sends up to 60 frames per clip, picked
where the picture changes the most (in a clip with subtitles, also where the speech pauses and where lines start), and the subtitles the clip shows, if it has any, to Claude (Haiku 4.5 unless you pick Sonnet
or Opus in Settings) or to ChatGPT (GPT-4.1 mini or GPT-4.1, if you pick one there), and puts the answer at the end of the comment, below your own text, which is
never changed. Before you run it, the panel shows how many videos will be sent, the price (with
Haiku, about $10 per 1000 one-minute clips) and how long it takes. Videos already described are skipped unless you tick Redo, and so are clips over 30 min.
Cancel keeps what is done. You need your own API key for the model's company, Anthropic for Claude or OpenAI for ChatGPT: set it in Settings.

The description is part of the comment, in the comment box with your text: edit it or delete it
there like any other text. It starts at a line beginning with `AI: ` and runs to the end of the
comment; a new run replaces only that part and never touches the text above it. Premiere Pro and
`.comment.txt` get the whole comment.

While markers are kept inside the video (Settings → Saving → Markers and ranges, the default), the
stories become white "AI" range markers Premiere Pro shows on the clip, the beats white point
markers, and the comment keeps only the summary. Each marker's name is a short title of a few words, and its comment says what happens.
The pauses it finds, stretches with no speech and nothing new on screen that you can cut to make a
story tighter, become cyan range markers named "Pause", so they stand out from the white ones.
A new run replaces the AI markers you left as they were, pauses too. A marker you renamed, moved,
resized, recolored or described is yours from then on, and a new run keeps it, even when it is
still white or cyan. With markers kept in the comment, or a format that cannot hold markers, the stories and beats
are lines of the description, in time order: a story as `0:00–0:14 text`, a beat as `0:04 text`; pauses are not marked. A segment marker you rename, move, resize, recolor or describe
becomes a line of your own above the description, and a new run keeps it.

Every run also saves the description in a file next to the video, with the video's name:
`MVI_0410.describe.json` next to `MVI_0410.mp4`. It holds the summary, the suggested In and Out,
the markers with their titles and descriptions, the tags the AI found and, for a clip with
subtitles, its pauses: stretches with no speech and nothing new on screen, which you can cut out to
make a story tighter (frename doesn't show them yet). A new run adds to the
file and keeps what you made or changed. While markers are kept inside the video, your later
changes to the markers and to the In and Out points go into the file too, and `Ctrl+Z` takes them
back there as well. The file goes with the
clip when frename renames or moves it, like the `.capt` file. If frename cannot read the file
there (for example, a newer version wrote it), it leaves the file as it is and the batch report
says so.

When a clip has a lead-in or lead-out around the part worth keeping, the description ends with
the In and Out the AI suggests (`Suggested In/Out: 00:00:03.200 – 00:00:11.800`). With the clip
open, it shows as an **AI** pill with an arrow next to the IN and OUT points; click it to set In
and Out to it, rounded to whole seconds like `[` and `]` (one undo step). frename never sets them
by itself.

The same request also says which of the folder's tags fit the clip, and how sure it is. With the
clip open they show under its name: click one (or press `F6` for the first) to add it, or **Add
all** (`Shift+F6`); each is one undo step, and nothing is added until you do. Tags the AI noticed
that the folder does not have are listed as ideas, never added. Turn this off in Settings →
Describe with AI.

**For the clip you have open**, without the batch panel: the sparkles button in the corner of the
comment box (next to the expand button) describes it with the settings you chose in Settings →
Describe with AI, and the captions button next to it generates its subtitles (below). Nothing
needs checking first. If something is missing, for example the key, you are told so, and the
settings open where it is set. Both are paid: on Haiku a clip usually costs about a cent or less, more on the larger models
(Settings → Describe with AI lists them), and the batch panel shows the price before you run
many clips. The button stays lit while the clip waits for its turn or is
being worked on. A second action asked for while one runs waits in line and starts when the one
before it ends: everything slow runs through one queue, one clip at a time. Press a lit button again
while its run waits to take it back out of the line; a run in work is cancelled from the strip or the
job page. The running job's page lists the runs that wait, each with
**Remove**, and the strip says how many wait.

**Notes for the AI.** Tell the AI what only you know about the footage: who is who ("the man who
appears most often is Eugene"), what to mark ("mark advertising billboards", "mark the moon"), which
tags to suggest ("suggest the tag `tea` wherever you see tea"). Type them in the **Notes for the AI**
box of the Describe with AI panel. They belong to the folder: they are saved in its `.frename` file
and travel with the footage. They go with every AI request in that folder: batch runs, the buttons in
the comment box, Suggest tags, and describing a marker. While the folder has notes, **Notes on**
shows next to those buttons, with the notes as its tooltip, so it is never a surprise why the AI said
"Eugene". Empty notes send nothing extra. **Extra line for this run** adds one line to the next run
only and is not saved ("this clip: the woman in red is Ana"). The notes are at most 2,000 characters,
add to the price the panel shows, and are sent to the AI company with the frames; names come only
from your notes, frename does not recognise faces. A tag you ask for that the folder does not have
comes back as an idea, never added; a thing you ask to mark can become an AI marker. Clips already
described are skipped unless you tick Redo, so after changing the notes tick Redo to describe them
again.

The tag button before them (`Ctrl+F6`) asks for tag suggestions for the open clip. It sends the same
request as the sparkles button, with the folder's tags, whatever Settings → Describe with AI says
about suggesting tags, so it costs the same as a description. A clip that has no suggestions yet is
described again: its AI description is replaced (what you wrote in the comment stays). A clip that
has suggestions is left alone, with a note saying so. If the AI found nothing to suggest, asking again describes the clip again. The suggestions show under the clip's name, and `F6` adds the first.

### Generate subtitles

**Generate subtitles** sends the audio of each checked video to [Soniox](https://soniox.com), a
paid speech-to-text service (about 10 cents per hour of audio), and saves the subtitles next to it as
`clip.srt`. Before you run it, the panel shows how much audio will be sent and about what it
costs. Under **Files to write** tick what you want: **SRT subtitles** (`clip.srt`, on by
default) and/or a **Premiere Pro transcript** (`clip.premiere.json`, for Text panel → Transcript →
Import Static Transcript in Premiere Pro); with neither ticked Run stays off. A video is skipped
only when every ticked file already exists (unless you tick **Replace existing subtitles**, which
applies to every ticked file), and a video found to have no speech is not sent again. If only one
of the files exists, adding the other is free when the video's transcript was saved earlier;
otherwise the video is transcribed again. When a Premiere transcript was written, the result
lists the files written for each video. Afterwards the panel lists
every video that got no subtitles and why. You need your own Soniox API key: set it in Settings →
Subtitles. Formats such as mkv, m2ts and avi need [ffmpeg](https://ffmpeg.org) on your PATH.

### Prepare clips

**Prepare clips** does both paid jobs for every checked clip in one run: first the subtitles
(Generate subtitles, for a clip that has none), then Describe with AI (summary, moments as
markers, the comment and tag suggestions, which you review as before). Check the clips you want
(All, Invert, Ctrl+click and Shift+click work as in any batch action), open **Prepare clips**, and
the panel shows what each step will do, what is skipped, the price of both steps added up, and
**Stop spending at**: a cap in US dollars for the whole run (empty means none). A clip whose next
step could take the run past the cap is not sent, the run stops, and **Run again** continues from
there once you raise the cap.

Each step skips what is already done, so nothing is paid for twice: after a stop, or a crash, or
the next day, run it again on the same clips and the finished ones pass at once. When a run stops
before the end, frename remembers which clips it did not reach; the next time you open Prepare
clips in that folder it says so and offers **Check them**. You can untick either step to do only
the other (for example only the descriptions of clips that already have subtitles).

When the run ends, the result lists **Similar footage**: groups of clips that look like the same
shot (duplicates, re-exports, a camera that did not move), found from the frames frename already
looked at, at no extra cost. **Check these clips** on a group checks exactly its clips, so you can
run another batch action on one group.

## Settings

The **Settings** button (top right of the window) opens Settings. Changes apply right away; **Close** or `Esc` closes it. It has five
pages:

- **Interface:** the UI language (follows your system by default, or pick English, Russian, German, French, Spanish, Italian, Brazilian Portuguese, Ukrainian, Serbian (Cyrillic or Latin), Japanese, Korean or Chinese (Simplified or Traditional);
  more languages are on the way), monochrome tags (a tag you added shows darker, one that is not
  in your list stays the lighter gray it always was), playing videos as soon as they open, and
  the subtitle size (Small, Medium, Large or Extra large), and **Time display**: how times are
  written under the video, in the marker and subtitle lists, on the In / Out chips and by
  `Ctrl+Shift+C` (the playhead time). **Default** is `01:05` (`00:01:05.250` when paused); **Premiere Pro** and
  **DaVinci Resolve** write `00:01:05:12`, hours, minutes, seconds and frames at the clip's
  frame rate. At 29.97 and 59.94 fps they count drop-frame, as the editors do: Premiere Pro
  writes `00;01;00;02`, DaVinci Resolve `00:01:00;02`. A clip without a steady frame rate keeps
  the default style. Markers saved in files, comments, subtitle files and the marker list's Copy and Export… keep their own formats, so they can be read back.
- **Saving:** a space after each tag in file names (`Food. Goat. clip.mp4`), and where comments,
  markers and in/out points are kept: inside the video, or in a text file (comments) or the
  comment (markers; in/out points as one line, `In/Out: 00:01:05.250 – 00:02:10.000`). While
  comments are inside the video, frename can tag the videos you comment ("Commented", or a tag
  you name). After a change here, Settings offers the batch action that updates the files
  you already have.
- **Describe with AI:** your Anthropic, OpenAI and Google (Gemini) API keys, each with a Get a key
  button (a model uses its own company's key; a model whose key is missing is listed as, for
  example, "GPT-4.1 mini — no OpenAI key", without its prices, and cannot be picked), kept in
  the system's password store (Windows Credential Manager, macOS Keychain, or a keyring such as
  GNOME Keyring on Linux), the model (Claude Haiku 4.5, Sonnet 5 or Opus 5, GPT-4.1 mini or
  GPT-4.1, Gemini 3.1 Flash-Lite or Gemini 3.5 Flash, with their prices once their key is saved),
  the language of the descriptions, and
  **Moments**: Only what stands out, the clip's stories and their beats (the default, and the
  only choice that suggests an In and Out), or Cover the whole clip, segments one after another, and whether it also suggests tags from the
  folder's tags (on by default).
- **Subtitles:** your Soniox API key (kept the same way), the languages spoken in your footage, and
  whether a subtitle is a short line or a whole sentence.
- **Updates:** **Check for updates**, then **Update and restart** when a newer version is out.
  frename also checks once a day by itself (you can turn that off) and puts a dot on the Settings button
  when an update is ready; it then opens this page. Nothing is downloaded until you click.
  Under the version, the page lists what changed in every version between yours and the new one.
  The first start after an update puts the dot on the Settings button again, with "What's new in
  0.X"; opening Settings shows what changed since the version before. **Release notes** shows the
  history of all versions, newest first, **Show more** adds older ones, and **All releases on GitHub**
  opens the full list. The notes are in English and need no connection, except for the versions
  newer than yours.

**From the keyboard:** see the [Settings window keys](#settings-window). `Tab` reaches **Close**
after the last option, and `Space` on a list goes forward and wraps; it does not open the list.

![Monochrome tags](frename-screenshot-mono.jpg)

## Your files and your data

- Tags live in the file names, and each folder's tag list lives in a `.frename` file inside that
  folder, so both travel with the footage.
- Markers, in and out points and comments are saved inside mp4 and mov files. A described clip
  also has its description in a `.describe.json` file of the same name next to it. Settings can
  keep comments in a `.comment.txt` file next to the video instead. Formats such as mkv, and a
  fragmented mov, cannot hold them, so for those frename keeps the comment and the in and out points
  in the text file, and markers are not available.
- frename sends your footage nowhere unless you ask. Describe with AI sends frames and
  subtitles to Anthropic, OpenAI or Google, depending on the model you chose, and Generate
  subtitles sends the audio to Soniox, both with your own API key. Your notes for the AI go with
  them, if the folder has any. Where the keys are kept: [Settings](#settings).
- On Windows, frename checks GitHub once a day for a new version (see [Settings](#settings),
  Updates). The Linux AppImage does not update itself.
