# 0.373
## Fixed
- After a crash, older unsaved work is no longer put over newer work you saved on the same clip. This could happen when another program held the recovery file open the whole time. The older work is kept in `recovery/kept`, and a message says so.
- When frename could not read a recovery file after a crash, opening that clip and leaving it unchanged no longer stops the next start from bringing the work back.

# 0.372
## Fixed
- After a crash, unsaved work in a recovery file that another program held open is no longer lost when you edit or save the same clip again. It is moved to `recovery/kept`, with a readable copy.

# 0.371
## Fixed
- A tag the AI suggests is offered again as soon as you take it off the clip, also when the clip had it in other capitals than the folder. Before, it came back only when the clip was opened again.
- When a folder has a tag in two spellings, for example `Night` and `night`, and the AI suggests both, only one is offered, and `Shift+F6` adds only one.

# 0.370
## Fixed
- Markers ⇄ comment now also adds and removes the tag "Commented" on clips whose only other text is an AI description. Before, such a clip got no tag with its first marker line, and kept the tag after the last one was gone.

# 0.369
## Fixed
- Writing a comment no longer adds the tag "Commented" a second time when the clip already has it in other capitals, for example `commented.A001.mp4`. Clearing the comment then removes it.

# 0.368
## Fixed
- A tag the AI suggests is no longer offered when the clip already has it in other capitals, for example `night` on `Night.A001.mp4`. Before, `F6` added it a second time. It is also no longer listed under Ideas when the folder has it.

# 0.367
## Fixed
- On Windows, after a crash in the middle of a rename, the comment, subtitles and saved frames again follow the clip at the next start when another program has frename's note of the rename open for a moment. Before, they could stay under the old name for good.

# 0.366
## Fixed
- On Windows, after a crash frename no longer says at a later start that your work was not applied when it was. This happened when an antivirus or a sync program had the recovery file open for a moment.
- On Windows, when unsaved work cannot be applied after a crash, a recovery file that another program has open for a moment is now also kept with its readable copy, and the message does not come back at the next start.

# 0.365
## Fixed
- A clip name with an emoji such as ✌🏽 or ☝🏽 is no longer cut with "…" at about half of its room in the file list.

# 0.364
## Fixed
- Export markers to text: "Run again" after a cancelled run no longer writes over the text of another clip with the same name (`A001.mov` and `A001.mp4`). The first clip keeps the text, and the other one is listed as not done, with the reason.

# 0.363
## Fixed
- `Ctrl+Shift+V` (go to the copied timecode) no longer says that the time is not in the clip while the clip is still loading or cannot be played.

# 0.362
## Fixed
- Notes such as "Not saved" and "Tags not saved" are now also shown on a clip that cannot be played, and while a clip is loading. Before, you did not see them there.

# 0.361
## Fixed
- When tags or "Notes for the AI" are not saved because the folder's `.frename` file has a typing mistake, the note now says so. It also names the file when only the `.frename` file, not the folder, is read-only. The same goes for an undo step on the tags.

# 0.360
## Fixed
- On macOS and Linux, a `.frename` or `.comment.txt` file that you protect with `chmod u-w` is no longer replaced when its group may still write it. A note says that the change is not saved.

# 0.359
## Fixed
- On macOS and Linux, frename no longer changes a folder's `.frename` file that you made read-only. A note says that the tags are not saved, as on Windows.

# 0.358
## Fixed
- A changed comment or in/out point is no longer replaced by the old one when the folder's `.frename` file could not be written during the save, for example because it is read-only or a sync program had it open.

# 0.357
## Fixed
- A note now tells you when "Notes for the AI" could not be saved because the folder is read-only or its `.frename` file is in use. Before, they were gone without a word when you opened the folder again.

# 0.356
## Fixed
- A `.frename` or `.comment.txt` file that is a symbolic link stays one when you save, so folders that share one tag list this way keep sharing it. Before, the first save replaced the link with a copy.

# 0.355
## Fixed
- On Windows, a comment you type on an online-only clip no longer replaces the one in the video when it begins with that whole comment, for example "Take 12 is better" over "Take 1".
- With markers kept in the comment, unsaved edits brought back after a crash no longer remove the markers inside an online-only clip.

# 0.354
## Fixed
- On Windows, tagging or batch renaming a clip that is online-only in Dropbox or OneDrive, and that frename had not read before, no longer deletes the comment and in/out points inside the video. A comment you type on such a clip is added below the one in the video.

# 0.353
## Fixed
- On Windows, a clip that is online-only in Dropbox or OneDrive keeps its marker count in the list when you tag it, and "Reset cache and reload" no longer empties its comment and in/out points there. Before, they were gone until the clip was downloaded.

# 0.352
## Fixed
- On Windows, a cleared comment is now really cleared when an antivirus, the search indexer or a sync program has its `.comment.txt` file open for a moment. Before, the old comment could come back.

# 0.351
## Fixed
- Saving a comment, a marker or an in/out point no longer makes a fragmented `.mp4` (a recording option in OBS and other recorders) unreadable for other programs when it has a timecode track or a copyright in its metadata.

# 0.350
## Fixed
- Saving a comment, a marker or an in/out point no longer makes a fragmented `.mov` (a recording option in OBS) unreadable for other programs. The comment and the in/out points of such a clip now go to its `.comment.txt` file, and it cannot have markers, as with mkv.

# 0.349
## Fixed
- On Windows, a save now waits a moment when an antivirus, the search indexer or a sync program has the file open. Before, the clip could keep its old name, or its comment was not saved, though nobody was using the file.

# 0.348
## Fixed
- For a video that was cut short by an unfinished copy, "Files not done" now says that the file is damaged. Before, the batch actions for comments, markers and in/out points said that it is read-only or in use, or that it cannot hold markers.

# 0.347
## Fixed
- On macOS and Linux, saving a comment no longer changes who may read and write its `.comment.txt` file. Before, a file shared with a team could become read-only for the others, and a private one could become readable by everyone. The same goes for exported markers, saved frames and the folder's `.frename` file.

# 0.346
## Fixed
- In the list of batch actions, the badge of a paid action ("Soniox + Anthropic", "No key") no longer covers the end of its name. It now stands under the name.

# 0.345
## Fixed
- When a clip was renamed, moved or deleted outside frename, a batch action now says "the file is no longer there". Before, "Files not done" gave a wrong reason, or the clip counted as unchanged.

# 0.344
## Fixed
- When a batch action cannot rename a clip, save its comment or move its in/out points, "Files not done" now says why, for example that another file already has the new name. Before, "Why" was empty.

# 0.343
## Fixed
- Clips from AVCHD cameras (`.MTS`) are listed.
- On Windows, `.mts`, `.m2ts`, `.ts`, `.mpg` and `.flv` clips now play. On Linux they do not play yet.

# 0.342
## Fixed
- `Ctrl+Z` back to a clip that was renamed, moved or deleted outside frename shows the comment and tags you left it with, so you can still copy them. Before, it came back without them.

# 0.341
## Fixed
- In/out points kept in the comment are no longer lost when the comment starts with a space or an empty line before the AI's text and that text has an `In/Out:` line.

# 0.340
## Fixed
- Tags, comments, markers and in/out points you change after you close frename or open another folder, while the clip's video is still closing, are now saved.

# 0.339
## Fixed
- Going to the next clip and straight back no longer loses the tags, comment or in/out points you just set, or leaves the player without the video. This could happen when you went back just as the clip's video closed.

# 0.338
## Fixed
- When Sync up cannot save the tag order (the folder is read-only or its `.frename` file is in use), that order is no longer saved later on its own, with the next tag you star or save.

# 0.337
## Fixed
- Closing frename while a batch job runs no longer loses the tags, comment and in/out points you just changed on the open clip.

# 0.336
## Fixed
- Clips play again when you click Run in batch mode while frename is about to close: it stays open until the job ends, and the clips you stepped to had no video.

# 0.335
## Fixed
- `Ctrl+Z` of the tag order lock or of Sync down no longer gets stuck after you moved a tag in a folder that is read-only or whose `.frename` file is in use.

# 0.334
## Fixed
- A folder's `.frename` file that cannot be read, for example after a typo in a hand edit, no longer fills the log while the folder is open.

# 0.333
## Fixed
- The player no longer stays blank when a batch job starts on the clip you just left.

# 0.332
## Fixed
- With the tag order locked, `Ctrl+Z` and `Ctrl+Y` of a moved tag now say when the new order is not kept, because the folder is read-only or its `.frename` file is in use.

# 0.331
## Fixed
- In a write-protected folder with no `.frename` file, such as a locked camera card, frename no longer tries to write that file over and over while the folder is open, which also filled the log.

# 0.330
## Fixed
- The tags, comment and in/out points of the clip you just left are no longer lost when you open another folder or close frename before the clip's video has closed. A video on a slow drive could take seconds to close.

# 0.329
## Fixed
- With markers kept in the comment, `Ctrl+Z` back to a time when a clip's markers were still in its video no longer loses them.

# 0.328
## Fixed
- With markers kept in the comment, `Ctrl+Z` and `Ctrl+Y` of a marker work again after you left the clip and came back. Before, `Ctrl+Z` did nothing, and `Ctrl+Y` could add the marker a second time.

# 0.327
## Fixed
- The file list no longer shows a name the clip does not have after several quick `Ctrl+Z`.
- `Ctrl+Z` no longer stops with "no longer in the folder" when a clip was saved under another name since you left it.
- Undoing the step to the next clip a second time (`Ctrl+Z`, `Ctrl+Y`, `Ctrl+Z`) keeps tags, a comment or in/out points that could not be saved, and shows the clip as unsaved.

# 0.326
## Fixed
- `Ctrl+Z` no longer stops with "no longer in the folder" after you undo several steps and redo them. This happened when a clip could not be renamed the first time you left it (it was in use, read-only, or the name was taken) and you tagged it again later.

# 0.325
## Fixed
- When you undo a tag, change something else and go to the next clip in quick succession, `Ctrl+Z` brings the clip back as you left it. Before, in/out points or a comment set in between could be lost on disk, the clip could be listed under an old name, or `Ctrl+Z` could stop working until you opened the folder again.

# 0.324
## Fixed
- Undoing and redoing the step to the next clip no longer loses the tag, comment or in/out points of the clip you left. This happened when the clip was read-only or open in another app the first time you left it, and you then went back past the change with `Ctrl+Z` and forward again with `Ctrl+Y`.

# 0.323
## Fixed
- An `In/Out:` line you type below an older AI description in a clip's comment now sets the in/out points. It was dropped, with a note that the file could not be written.

# 0.322
## Fixed
- Tags keep their place in the tag grid when you go to the next clip. A tag you added after deleting others, starred after adding others, or brought back with `Ctrl+Z` on the same clip could jump to another place.

# 0.321
## Fixed
- When the folder's tags cannot be saved (the folder is read-only, or its `.frename` file is in use), `Ctrl+Z` and `Ctrl+Y` of a starred, added, saved or deleted tag, or of Sync up, now say so and change nothing. Before, nothing was said, and a star could look changed when it was not.
- Undoing Sync down or the lock now works in such a folder.

# 0.320
## Fixed
- An `In/Out:` line typed into a clip's comment no longer brings up "frename closed unexpectedly … was not applied" at the next start, after it was saved.
- When such a line cannot be saved because the file is read-only or in use, frename says so also when the clip already had in/out points.

# 0.319
## Fixed
- `Ctrl+Y` brings back everything you undid when you tag a clip, go on to the next one, and press `Ctrl+Z` more than once. It used to stop with "Not changed: … is no longer in the folder", and you stayed on the tagged clip.

# 0.318
## Fixed
- The tag grid keeps its place when you star the first tag or unstar the last one. It used to jump back to the top.

# 0.317
## Fixed
- `F2 F2` on a marker that is already there now opens its name for typing. The second `F2` used to close it again, and what you typed went to the tag search.

# 0.316
## Fixed
- A white AI marker from before AI markers had short titles (a long name, no comment) keeps its short title and full text in the clip's `.describe.json` when the clip is saved again (for example after you change another of its markers); a second save used to make the long sentence its title again, with no description.

# 0.315
## Added
- Describe with AI marks the pauses it finds (no speech and nothing new on screen, stretches you can cut to make a story tighter) as cyan range markers named "Pause", so in Premiere Pro they stand out from the white stories and beats. A new run replaces them like its other markers; a pause marker you change is yours. Pauses are marked only while markers are kept inside the video (the default).

# 0.314
## Fixed
- The note in the bar under the video (for example "Busy: Describe with AI") now ends in "…" when it does not fit, instead of being cut in the middle of a letter. Point at it to see all of it.

# 0.313
## Fixed
- In a batch job, a long clip name ends in "…" instead of being cut in the middle of a letter: on the running job's page, in the list of runs that wait, and in the strip above the toolbar of the file list. Point at the name to see all of it.

# 0.312
## Fixed
- In batch mode, moving to the next or previous file with the arrow keys no longer stops with the file half under All and Invert at the bottom of the list. When the count of checked files moves to a second line (a narrow list, a longer language, or a search that hides checked files) and now covers the open file, the list scrolls just enough to show it.

# 0.311
## Fixed
- Turning batch mode on or off no longer makes the file list jump: All, Invert and the count of checked files are now under the list, above the toolbar, so the files stay where they were. If these would cover the open file, the list scrolls just enough to show it. The All checkbox now lines up with the files' checkboxes.

# 0.310
## Changed
- Describe with AI, with Moments set to Only what stands out (the default), now marks a clip's stories and their beats. Each range marker is a story: a stretch that tells a story on its own and could be posted as a short video by itself. Stories may overlap, and a fast montage is one story. A clip that is one story gets no range marker, nor does a story that is the suggested In and Out: the summary or the In/Out says it. Point markers are the beats, at most 20 a clip: one per scene, subject or shot of a montage, each on the frame that makes the best screenshot. With markers kept in the comment, the beats are point lines of the AI block.
- A clip's description file (`clip.describe.json`) now also lists its pauses: stretches with no speech and nothing new on screen, which you can cut out to make a story tighter. They are found only for clips with subtitles. frename doesn't show them yet.

# 0.309
## Changed
- Describe with AI, for a batch or for a marker, now says why a clip was not described when it is blank (one flat color and no subtitles: nothing is sent, nothing is billed), when it shows sexual content (any, adult content included: it is never described), when the AI declines it, or when the AI provider's safety system blocks it. That clip is marked not done and the run goes on with the others. A clip the AI looked at and declined is still billed, and counts toward the run's cost.

# 0.308
## Changed
- The window has one bar at the top instead of two, so the video, the list and the tags get more room: the folder's name, the Single file / Batch switch and Settings are in frename's own title bar. Drag its empty part to move the window, double-click to maximize, right-click for the window menu; on Windows 11, Win+Z opens the snap layouts.

# 0.307
## Fixed
- With markers kept in the comment, a white marker of your own on a described clip (an AI marker you renamed, moved, resized or described, or one you made white) now stays yours after the clip is saved and opened again. Before, it came back as the AI's, and the next Describe with AI run dropped it, with your text.

# 0.306
## Changed
- Describe with AI now picks the frames of a clip with subtitles where the speech pauses and where lines start, so the AI sees what happens when someone starts or stops talking. It sends as many frames as before and costs the same.

# 0.305
## Fixed
- A white marker of your own on the same moment as an AI marker is no longer merged into the AI one by Markers ⇄ comment. Before, the next Describe with AI run could drop it, with your text.

# 0.304
## Fixed
- A marker you copy and paste in Premiere now gets one entry of its own in the clip's `.describe.json`, and keeps it. Before, frename gave the copy a new entry each time it opened the clip, until you changed its markers.

# 0.303
## Added
- Every AI description is now also saved in a file next to the clip, with the clip's name and `.describe.json` at the end. It keeps the summary, the suggested in and out points, the markers and the tags the AI found. A new run adds to it and keeps what you made or changed, and the file moves with the clip when frename renames or moves it.
- Your changes to markers and to the in and out points now go into that file too, and `Ctrl+Z` takes them back there as well.

## Changed
- AI markers now have a short title as their name, and the description as their comment.
- A new AI description now keeps every AI marker you renamed, moved, resized, recolored or described. Before, it kept only the ones you gave another color.

# 0.302
## Fixed
- Undo now works every time on a clip whose name repeats a tag (rough.rough.clip.mp4). Before, Ctrl+Z after ticking or moving that tag could sometimes do nothing.

# 0.301
## Fixed
- After a crash, a name you typed that only changes the spacing and was not saved yet (Premiere held the file) is restored as typed. Before, frename said it restored the clip but kept the old spelling.

# 0.300
## Fixed
- When a name you typed that only changes the spacing was not saved because Premiere held the file, dragging the clip now saves it first; if the file is still held, the drag does not start. Before, Premiere got the clip under its old spelling, and its name changed later.

# 0.299
## Fixed
- French: « and » now stay with the quoted words when a line wraps, in three messages (the Gemini hint in Settings, an unreadable time, a search with no result).

# 0.298
## Fixed
- `Ctrl+C` and the full name over a row give the clip's name as it is on disk (`Food. Goat. clip.mp4`), not `Food.Goat.clip.mp4`.
- The name box accepts a name that is free on disk, even when another clip spells the same name another way.
- A typed name that only changes the spacing and cannot be applied (Premiere holds the file) now says it was not saved.

# 0.297
## Fixed
- Settings → Saving: after you change "Space after each tag", the note says that file names change only when their tags do (the button below it changes the names you already have). Before, it said they change when saved, which no longer happens to a clip you only opened.

# 0.296
## Fixed
- In Russian, French, Italian and Serbian, the tip on "Notes on" in the comment box names the batch action as the action list does ("Describe with AI"), so you can find where to edit the notes. Russian says "AI" throughout, as in the rest of its text.

# 0.295
## Fixed
- A marker named with ` -- ` or ` — ` in it (`Take 3 -- nice light`) keeps its whole name when markers are kept in the comment, and through "Markers → comment" and "Comment → markers". Before, it came back as `Take 3`, and the rest went into its comment, which frename does not show. Such a name is now written in quotes in the comment and in copied or exported markers.

# 0.294
## Fixed
- A clip you only looked at keeps its name on disk. Before, leaving it changed the spacing after its tags (`Food. Goat. clip.mp4` became `Food.Goat.clip.mp4`) or removed a doubled dot or extra spaces, although you changed nothing, so Premiere could lose the clip. A name you type is kept as typed. To change the spacing of existing names, run Apply tag spacing.

# 0.293
## Fixed
- On a write-protected card or a read-only share, a change to the folder's tags that cannot be saved (adding, deleting, starring or reordering one) now says so in a note, instead of being lost without a word.

# 0.292
## Fixed
- `Ctrl+Z` of moving a "+" tag (one only in the clip's file name) to another place in the name works after you left the clip or undid a later step, and so do `Ctrl+Y` of deleting one and `Ctrl+Z` of removing one that became a folder tag in between (as "commented" can when you write a comment). Before, nothing happened and no older step could be undone.

# 0.291
## Fixed
- A folder on a write-protected card or a read-only share shows the built-in tags (pick, skip, review…) instead of none. Before, the tag panel stayed empty and nothing said why.

# 0.290
## Fixed
- When another program holds one of a clip's files open (its subtitles, transcript, `.comment.txt` or a saved frame), tagging no longer renames the clip without it: the clip keeps its name with all its files, and frename says it was not saved, as when the video itself is held. Before, the clip was renamed, that file stayed behind under the old name with nothing said, and `Ctrl+Z` of the change was refused.

# 0.289
## Fixed
- `Ctrl+Alt+←` / `→`, `Alt+←` / `→` and `Home` now stay with the text while you type a time, or type in "Extra line for this run" or "Stop spending at" in batch mode, as they do in the comment box. Before, they also turned the open clip (and saved the turn), stepped it a frame or sent it back to the start.

# 0.288
## Fixed
- `Delete` and `Enter` leave alone a selected tag that your tag search hides. Before, after you typed a search and clicked away, `Delete` could remove that hidden tag from the folder.

# 0.287
## Fixed
- `Ctrl+Z` brings back a tag you removed that was only in the clip's file name (shown with "+"), in its old place in the name, also after you left the clip or undid a later step. Before, `Ctrl+Z` did nothing, said nothing, and no older step could be undone.

# 0.286
## Fixed
- `Ctrl+Z` or `Ctrl+Y` of a move to another clip whose file was renamed, moved or deleted outside frename now says so in a note, with the file's name. Before, nothing happened and nothing was said.

# 0.285
## Fixed
- After `Ctrl+Z` takes back a move to the next clip, the clip you return to no longer says "All changes saved" while its new tags are not in its file name yet. Those tags are now kept in the recovery journal, so a crash does not lose them, and `Shift+F11`, `Ctrl+F11` and dragging the clip out save it first.

# 0.284
## Fixed
- `Ctrl+F` or `Ctrl+R` pressed while you type a comment now takes the cursor out of the comment box: its focus ring goes, and `Ctrl+Z` undoes what you typed as one step. Before, the box still looked active and `Ctrl+Z` did nothing until you clicked somewhere.

# 0.283
## Fixed
- On Windows, `Ctrl+Y` after `Ctrl+Z` undid a move to another clip works again: the clip you left gets its new name back and you are on the next clip. Before, the player held that clip's file and nothing happened.
- An undo or redo step the system refuses (the clip is open in another app, or read-only) now says so in a note instead of doing nothing.

# 0.282
## Fixed
- With comments in a text file, clearing the comment of a clip whose `.comment.txt` is read-only keeps the file and says the comment was not saved, as typing a new one does. Before, on macOS and Linux the read-only file was deleted without a word.

# 0.281
## Fixed
- With the comment box on the whole panel (⛶), `Delete`, `Enter`, `Shift+Space`, the arrows and letters do nothing to the tags you cannot see, as in fullscreen. Before, `Delete` could remove the selected tag from the folder, and `Shift+Space` could tag or untag the clip, out of sight.

# 0.280
## Fixed
- The subtitle file you picked for a clip stays picked when the clip's tags are changed outside frename (in Explorer, or by the restore after a crash), as its resume point does. Before, the clip went back to its first subtitle file, and Describe with AI sent that one.

# 0.279
## Fixed
- `Esc` with the file list's filter menu or the video's More (⋯) menu open closes that menu and does nothing else. Before, the menu stayed open and `Esc` cleared the file and tag searches instead (or left batch mode or the subtitle and marker search).

# 0.278
## Fixed
- A frame saved with `F12` is written aside first and then put in place. Before, a save that failed part-way (a full disk, a network drive that dropped) could leave a cut-off picture, or spoil the frame saved earlier at the same moment, while the note said it was not saved.

# 0.277
## Fixed
- In batch mode, typing in "Notes for the AI" keeps `Ctrl+Alt+←`/`→`, `Alt+←`/`→` and `Home` in the text. Before, they also turned the clip (and saved the turn), stepped its video a frame, or, while "Resumed at" showed, sent it back to the start.

# 0.276
## Fixed
- In fullscreen (F5), the tag keys (`Delete`, `Enter`, `Shift+Space` and the arrows) do nothing, because the tag panel is hidden. Before, they acted on it out of sight: `Delete` could remove a tag from the folder's tags, `Enter` could add one, and `Shift+Space` could tag or untag the clip.

# 0.275
## Fixed
- In fullscreen (F5), Space plays and pauses, even when the comment box had the keys before. Before, the keys still went to the comment box or the tag search hidden under the video, so Space typed a space and letters could change the clip's comment out of sight.

# 0.274
## Fixed
- A name of joined emoji, such as 👨‍👩‍👧, 👍🏽 or ❤️, is measured as the one emoji each draws, so it is cut with "…" where it really ends. Before, each counted two or three emoji wide and the name was cut at a fraction of its room.

# 0.273
## Fixed
- A search hit in a comment, a pasted text the player cannot read as a time, and a batch failure reason are cut between whole flags and emoji. Before, the cut could leave half a flag, a lone boxed letter.

# 0.272
## Fixed
- A name cut with "…", such as 🇺🇸🇩🇪🇫🇷.mp4 in a narrow file list, keeps its last flag or emoji whole. Before, the cut could fall inside one and leave half of it, such as a lone boxed letter from a flag.

# 0.271
## Fixed
- A Korean or Japanese name copied from a Mac (where its letters are stored apart) is no longer cut with "…" where it fits, in the recent folders list, the file list's tag chips and the tag grid. Before, it was measured up to three times too wide.

# 0.270
## Fixed
- A tag, marker name, comment or folder name made of emoji, such as 🎉🎉🎉, fits its chip or is cut with "…" inside its row. Before, its last emoji could be sliced at the edge, and in the file list it could push the clip name's "…" out of the row.

# 0.269
## Fixed
- With the interface in Japanese, Korean or Chinese, a long name in Latin letters is cut with "…" on one line, as in English. Before, it could wrap onto a second line or run past its row, for example a long folder name in the recent folders list.

# 0.268
## Fixed
- In the file list, a clip name made of emoji, such as 🎉🎉🎉.mp4 or ✅✅✅.mp4, is cut with "…" when it does not fit the row. Before, it could be cut at the row's edge with no "…".

# 0.267
## Fixed
- When the batch panel is narrow, the clips waiting behind a running job keep their names, and their Remove buttons fit. Before, a name could disappear and the button's text ran out of it.

# 0.266
## Fixed
- In the batch panel, the step of the clip a running job is working on (for example "transcribing… about 1 min left") is no longer squeezed to a word a line by a long clip name. The name is cut instead.

# 0.265
## Fixed
- In the marker list, a comment of several lines whose first lines fill the row's three lines no longer gets a fourth line for its "…".

# 0.264
## Fixed
- When the batch panel is narrow, a running job's counts and the step of the clip in work no longer run past the panel's edge. The times and the step move onto their own lines.

# 0.263
## Fixed
- In the file list, a Japanese or Korean clip name copied from a Mac is no longer cut with "…" when the whole name fits.

# 0.262
## Fixed
- In the marker list, a long Chinese, Japanese or Korean comment now stops at three lines with "…", like other comments. Before, it showed five lines.

# 0.261
## Fixed
- A Chinese, Japanese or Korean marker name over the video is now cut with "…" when it is longer than the player. Before, it ran past the player's edge and lost its pencil.

# 0.260
## Fixed
- In the file list, a clip name with accents written as separate marks, as names copied from a Mac often are, is no longer cut with "…" when the whole name fits.

# 0.259
## Fixed
- When the batch panel is narrow, its close button, the result's figures and the buttons at the bottom no longer get squeezed or run past its edge. They move onto a second line, and so does the note that says why an action cannot start yet.

# 0.258
## Fixed
- In the file list, a clip whose name is in Chinese, Japanese or Korean now ends in "…" when the row is too narrow for it, instead of being cut off partway through the name or its extension.

# 0.257
## Fixed
- "Tag commented videos", "Markers ⇄ comment" and the other batch actions that rename clips now say why a clip kept its name when the new name would make the names of its saved frames, subtitles or transcript too long. Before, they only said "Done with problems".

# 0.256
## Fixed
- A Chinese, Japanese or Korean tag name no longer runs past its chip in the tag grid, over the star and into the next cell. The grid now measures tag names as they are drawn, so such a tag gets the room it needs, or is cut with "…" when it is very long.

# 0.255
## Fixed
- In the file list, a row whose clip has a Chinese, Japanese or Korean tag no longer squeezes its tags past the row. Such a tag takes the room it is drawn in, and tags that do not fit go into the "+N" count as other tags do.

# 0.254
## Fixed
- Tagging a clip with a long name no longer leaves its saved frames, subtitle files or transcript behind under the old name. When the new name would make their names too long for the folder, the clip keeps its name (its comment and in/out points are still saved), and a note says so. Before, the clip was renamed and they stayed under the old name: its frames no longer showed, its subtitles were lost, and Generate subtitles paid to transcribe it again.

# 0.253
## Fixed
- With the Settings window in front, `F1`, `F2`, `F3`, `F12` and the other video keys no longer act on the clip behind it. Before, `F2` there added a marker to the open clip, `F12` saved a frame, and `Ctrl+F2` sent a paid AI request.

# 0.252
## Fixed
- When Describe with AI or Prepare clips stops or a clip fails (a rejected key, no credit, no connection, an answer that cannot be read), Markers ⇄ comment cannot change a clip, or a key cannot be saved or removed in Settings, the reason is now in your language. Before, it was in English.

# 0.251
## Fixed
- A folder from a drive or camera card that has been on a Mac no longer lists macOS's hidden `._` files (one next to every clip) as clips. Before, each showed as a clip that did not play, and tagging it renamed it.

# 0.250
## Fixed
- When another program renames, moves or deletes the clip open in frename, leaving it now says the clip is no longer there and nothing was saved to it. Before, its comment went into a stray `.comment.txt` without a word, and could later replace the comment of a clip that came back under that name.

# 0.249
## Fixed
- Opening the clip you just stepped to again ("Open with", or dropping it on the window) now waits until its folder is read again. Before, in rare timing, it opened too early, and what you changed on it then was lost when the folder came in.

# 0.248
## Fixed
- While another folder is still opening, Run does nothing and a clip you stepped to just before no longer opens. Before, a batch action started then could keep the new folder from ever opening (`PgUp`, `PgDn` and `Ctrl+Z` stayed off until you opened a folder again), and that clip's edits were lost when the folder came in.

# 0.247
## Fixed
- With comments kept in the video, a clip that still had a comment text file from before (`clip.mov.comment.txt`) and could not be renamed after a tag change (Premiere had it open) no longer shows its old comment again. Before, the old text file won over the new comment, and leaving the clip wrote the old one back into the video.

# 0.246
## Fixed
- Prepare clips: the clips a stopped run did not reach are remembered correctly across a restart even when a clip name or the folder's path has a `;` in it. Before, **Check them** checked only some of those clips, or was not offered at all.

# 0.245
## Fixed
- Prepare clips remembers the clips it did not reach, and its "Stop spending at" cap, after a restart even when you ran another batch action or described one clip in between. Before, any other run made it forget them, so it no longer offered **Check them**.

# 0.244
## Fixed
- Batch action "Markers ⇄ comment", either direction: a clip whose change could not be saved (the "Commented" tag would have renamed it to another clip's name, or the file could not be written) now shows as not done. Before, it said Done though nothing had changed.

# 0.243
## Fixed
- While another folder is still opening, `PgUp`, `PgDn`, the Previous and Next buttons, `Ctrl+Z` and `Ctrl+Y` no longer open a clip of the folder you are leaving, and a clip you drop on the window opens with its own folder. Before, a clip of the old folder opened, and what you changed on it was lost without a word when the new folder finished loading.

# 0.242
## Fixed
- With comments kept in the video, a clip that could not be renamed after a tag change (Premiere had it open, or the new name was too long) no longer gets its old comment back. Before, the next time you opened the folder it showed the comment from before, and leaving the clip wrote that old comment into the video over the new one.

# 0.241
## Fixed
- `Ctrl+Z` and `Ctrl+Y` while you type a time under the video, or in a one-line field of batch mode ("Extra line for this run" in Describe with AI, "Stop spending at" in Prepare clips), no longer undo or redo a change to a clip. Before, they could take back a turn, a marker or a tag, or go back to the previous clip and lose the typed time.

# 0.240
## Fixed
- Export markers to text: of two clips with one name (`A001.mov` and `A001.mp4`), the first now keeps `A001.markers.txt` and the second is skipped with the reason. Before, the second replaced the first one's text and both said Done.

# 0.239
## Fixed
- A tag typed in other capitals with accented or non-Latin letters ("лес" for "Лес", "été" for "Été") now finds the tag you have, as it already did for A–Z. Before, frename offered to create a second tag of the same name.

# 0.238
## Fixed
- Ctrl+Z after a batch action that ended while the clip you left was still being saved now takes back what you changed on the new clip first, as it does otherwise. Before, it went back to the clip you left first, and the next Ctrl+Z could act on the wrong clip.

# 0.237
## Fixed
- Ctrl+Z and Ctrl+Y do nothing while you type a new file name in the file list. Before, they undid or redid the last change, which could take you back to the previous clip and drop the name you were typing.

# 0.236
## Fixed
- Ctrl+Z or Ctrl+Y pressed right after moving to another clip, while the clip you left is still being saved, no longer changes the clip you moved to. Before, it could undo the last change of the clip you left on the new clip (for example, uncheck its tag), and Ctrl+Y could not bring that change back. Now the keys do nothing until that save is done, usually a moment later. A change you make on the new clip during that moment is now the first one Ctrl+Z takes back, before the move.

# 0.235
## Fixed
- In the comment box, the file search, a file name or the time field, Ctrl+V only pastes the text and Shift+Space only types a space. Before, Ctrl+V also pasted copied tags onto the clip, and Shift+Space toggled a tag. In the tag search they still paste or toggle tags.

# 0.234
## Fixed
- If you open a folder while another one is still loading, the new folder stays open and frename opens it next time. Before, the first folder replaced it when it finished loading.

# 0.233
## Fixed
- Ctrl+Z after writing a comment no longer takes back In and Out points (`[`, `]`) or tags set while the comment box was open: each is its own step, in the order you made them. Before, undoing the comment took them back too, and the next Ctrl+Z did nothing.

# 0.232
## Fixed
- On the file name card, a clip's name moves under its IN and OUT times when they leave it too little room (for example with a Premiere or Resolve time display), and a name too long for the card continues on the next line. Before, it was cut off at the card's edge.

# 0.231
## Fixed
- In the marker list, with a Premiere or Resolve time display, the "In/out points" label stays on one line and ends with "…" when it does not fit. Before, in Russian it wrapped and its second line was cut in half.

# 0.230
## Fixed
- Three system windows now use your language: the folder picker of "Import from an old frename folder", the file type in the marker list's Export…, and the question at the first start that offers to import settings from an older frename. Before, they were in English.

# 0.229
## Fixed
- In batch mode, when the file list is narrow, the count of checked files moves to its own line under "All" and "Invert". Before, it was drawn over the first file and the next panel, and "hidden" could be cut off.

# 0.228
## Fixed
- In the marker list, the "Describe N markers?" question and its buttons have the same margin as the rest of the list. Before, they sat against the panel's left edge.

# 0.227
## Fixed
- Subtitle files saved as "Unicode" (UTF-16) or "ANSI" (for example Windows-1251) by another program now show their text. Before, a UTF-16 file showed no subtitles, and an ANSI file showed "�" instead of each letter outside English (Cyrillic or accented letters).

# 0.226
## Fixed
- On Windows and macOS, a clip renamed only in case outside frename (`A001.MOV` to `A001.mov` in Explorer) keeps its saved frames and subtitles. Before, the file list did not show its subtitles icon or count it in the "have subtitles" filter, and adding a tag left its frames behind under the old name.

# 0.225
## Fixed
- On Windows and macOS, a clip whose name was changed only in case outside frename (`A001.MOV` to `A001.mov` in Explorer) keeps its comment. Before, the comment file was not found, the comment box was empty, and the next change to the clip deleted the file.

# 0.224
## Fixed
- A comment file saved by Notepad as "ANSI" (for example Windows-1251) or "Unicode" (UTF-16) is now read, and saved back as UTF-8. Before, the comment showed as empty and was deleted at the next change to the clip.

# 0.223
## Fixed
- In/out points that could not be saved now bring the note that they were not saved, and your change is applied again at the next start. Before, some cases said nothing: an in point past the clip's end with a read-only comment file, or a full disk while the points are kept in the video.
- A comment file that another program holds open now brings the note that it is read-only or open in another program. Before, the note said the file name was too long or the folder was read-only.

# 0.222
## Fixed
- In French, the question mark of the "remove the Gemini key" question no longer wraps to a line on its own.

# 0.221
## Fixed
- In French, a colon or semicolon no longer wraps to the start of a line on its own in a few texts.

# 0.220
## Fixed
- Leaving a clip with in/out points no longer downloads an online-only (cloud) video just to check where its points were saved.
- The note about a comment or in/out points that could not be saved is worded more naturally in French, Spanish, Russian, Ukrainian and Japanese.

# 0.219
## Fixed
- An in point at the very start of a clip, or an out point at its very end, no longer brings a note at the next start that your unsaved work was not applied.

# 0.218
## Fixed
- A comment whose save only tidied its spacing or invisible characters no longer brings a note at the next start that your unsaved work was not applied.
- A comment of only invisible characters, which is saved empty, no longer brings a note that it was not saved.

# 0.217
## Fixed
- A marker whose name or comment holds an invisible NUL character (it can come with a paste) no longer stops every marker of the clip from being saved: the character becomes a space.

# 0.216
## Fixed
- A comment kept inside the video that holds an invisible NUL character (it can come with a paste) is no longer wiped on save, with a note wrongly blaming the file name: the character becomes a space.

# 0.215
## Fixed
- When a changed comment or in/out points cannot be written, because the comment file or the video is read-only or open in another program, a note now names the clip and says why.

# 0.214
## Fixed
- Settings now says when the tag for videos with a comment is named like an In/Out point (`in_00_00_07`), which can never be a tag. Such a name turns that tag off instead of silently never appearing.

# 0.213
## Fixed
- An old tag whose name a file name cannot hold ("AC/DC", "v1.2") can no longer be put on a clip, where it was lost or broke the name on save. A note says to delete it and make one with another name.

# 0.212
## Fixed
- Taking a frame before the clip shows a picture no longer leaves an empty `.jpg` next to it and says "Frame saved": it says no frame was taken.

# 0.211
## Fixed
- A tag named like an old in or out point (`in_00_00_07`) can no longer be created: the clip lost it on the next save. The tag search says why instead of offering to create it.

# 0.210
## Fixed
- A frame that cannot be saved next to its clip (a very long file name, or a read-only folder) now says so, instead of saying "Frame saved".

# 0.209
## Fixed
- A tag can no longer contain a dot: it separates the tags in a file name, so a tag like "v1.2" came back as two tags, "v1" and "2". Typing a name with a dot in the tag search says so instead of offering to create it.

# 0.208
## Fixed
- When a comment cannot be saved to its `.comment.txt` file (a very long file name, or a read-only folder), frename now says so instead of losing it silently.

# 0.207
## Fixed
- With the comment kept in the video, a crash while frename renames a clip can no longer bring back an older comment from a leftover `.comment.txt` file.

# 0.206
## Fixed
- A tag can no longer hold a character a file name cannot (`\ / : * ? " < > |`): typing one in the tag search says so instead of offering to create it. Before, a tag like "AC/DC" moved the clip into a folder `AC` or made every save fail.

# 0.205
## Fixed
- If frename crashes or is closed by force while it renames a clip, the next start moves the clip's comment, subtitles and screenshots to the new name.

# 0.204
## Added
- The player shows the `.capt` file that Generate subtitles saves next to a clip as its subtitles, with the speakers' names, first among the clip's subtitle files; the CAPT button switches back to it.

# 0.203
## Fixed
- When the file search finds a word far into a long comment line in Japanese, Korean or Chinese, the word now shows in the row instead of being hidden past its end.

# 0.202
## Fixed
- A comment line that the file search found ends in "…" when it does not fit, also in Cyrillic, Japanese, Korean or Chinese, instead of being cut off with no sign that text is missing.
- The folder path under a recent folder's name stays on one line and starts with "…" when it does not fit, also in Cyrillic, Japanese, Korean or Chinese.

# 0.201
## Fixed
- Settings → Describe with AI: a model whose key is not saved yet now fits the Model list, in every language; it reads "GPT-4.1 mini — no OpenAI key".

# 0.200
## Fixed
- Folder names in the recent folders list, and the first comment line in a file's row, end in "…" when they do not fit, also when they are written in Cyrillic, Japanese, Korean or Chinese, instead of being cut off with no sign that text is missing.

# 0.199
## Fixed
- Dragging a divider no longer closes frename when the window is narrower than its usual minimum (some window managers allow that); the divider just stays where it is.

# 0.198
## Fixed
- In a narrow file list or tags area, the search field's hint ("Find a file or a comment") ends in "…" when it does not fit, instead of stopping with no sign that text is missing.

# 0.197
## Fixed
- Clearing an In or Out point twice in a row (a quick double click on its ×) no longer adds an undo step that does nothing, and Redo stays available.

# 0.196
## Fixed
- Settings → Describe with AI: the model list no longer has English words in other languages; the line under it says, in your language, what the prices are.

# 0.195
## Fixed
- When the tags area is narrow, the line over the tag grid ("Reordering below reorders the folder") ends in "…" instead of being cut off in the middle of a word; hover it for the whole sentence.

# 0.194
## Fixed
- Pressing `[` or `]` again on the frame that is already the In or Out point, or pasting the tags a clip already has, no longer adds an undo step that does nothing, and Redo stays available.

# 0.193
## Fixed
- While a batch job runs, the line over the file list that says the checks are locked no longer runs over the search field when it takes two lines (in Russian, or with a narrow list): the line grows to fit its text.

# 0.192
## Fixed
- A crash or a full disk while frename saves a comment to a `.comment.txt` file, or writes markers to a text file, no longer leaves that file empty or cut off.

# 0.191
## Fixed
- The buttons in the corner of the comment box no longer cover the end of a long first line: the text wraps before them. While the folder has notes for the AI, or the comment fills the panel, the buttons get their own row above the text.

# 0.190
## Added
- Generate subtitles also saves `clip.capt` next to the video: the whole transcript as plain text. frename does not use it yet; it moves with the clip when you rename it. Replace overwrites it.

# 0.189
## Fixed
- After renaming the open clip in its row, F12, Rotate and describing a marker with AI work on the clip under its new name, not the old one: F12 no longer leaves a picture named after a file that is gone, and Rotate no longer says the file is not there. Saving markers and exporting them as text use the new name too.

# 0.188
## Fixed
- Clicking a tag chip in the file name without moving it no longer records an undo step: Redo stays available after a click, and one Ctrl+Z undoes the last real change instead of the click.

# 0.187
## Fixed
- Undoing the delete of a tag puts it back in the file name where it stood, not where it sits in the tag grid: with the name `A.C` and the grid order C, A, deleting C and pressing Ctrl+Z no longer turns the name into `C.A`.

# 0.186
## Fixed
- Opening another clip of the folder by its path (the file picker, dropping a file, "Open with") is now one undo step, like clicking it in the list: Ctrl+Z goes back to the clip you left instead of undoing that clip's edits on the clip you just opened.

# 0.185
## Fixed
- A folder's `.frename` that cannot be read (a typo from editing it by hand) is no longer replaced by the default tags when the folder is opened: it stays as it is, and the log says why nothing was saved.

# 0.184
## Fixed
- A video that is read-only or open in another program no longer shows "Markers not saved" at every save: with the markers stored in the video it says so once, like markers kept in a comment.

# 0.183
## Added
- Search the lists over the video. Press `Ctrl+F` (or the magnifier in the list's header) to find a moment by its words: the Subtitles tab searches the text of the cues, the Markers tab searches names, comments and times (type `1:03` to find the marker at that time). Only the matching rows stay, with the words marked, and the tabs show how many match ("Markers 2 of 14"). `Enter` or the arrows beside the field go to the next or previous match and the video jumps to it; `Esc` clears the text, then closes the bar. The text is matched like the file search: every word, any case. Opening another clip starts with an empty search.

# 0.182
## Changed
- Settings and the Single file / Batch switch moved from the file list's toolbar to a bar of their own under the window's title bar. The switch is now two clearly labelled choices instead of a lone icon, and in batch mode shows how many files are checked. The toolbar under the list keeps only the file buttons.

# 0.181
## Added
- The interface in Traditional Chinese (繁體中文): follows the system language (Taiwan, Hong Kong and Macao), or pick it in Settings → Language.

# 0.180
## Added
- The interface in Simplified Chinese (简体中文): follows the system language, or pick it in Settings → Language.

# 0.179
## Added
- The interface in Korean (한국어): follows the system language, or pick it in Settings → Language.

# 0.178
## Added
- The interface in Japanese (日本語): follows the system language, or pick it in Settings → Language.

# 0.177
## Added
- Notes for the AI: a text box in the Describe with AI panel for what only you know about the footage ("the man who appears most often is Eugene", "mark advertising billboards", "suggest the tag tea"). The notes are kept in the folder's `.frename` file and go with every AI request in it: batch descriptions, the clip buttons, tag suggestions and marker descriptions; the price counts them. **Notes on** next to the AI buttons shows when the folder has notes. An extra line for one run is not saved.

# 0.176
## Added
- Settings → Updates shows what changed: before updating, every version between yours and the new one; after updating, what is new (the Settings button carries a dot); and **Release notes** for the history of all versions, offline too.

# 0.175
## Changed
- Fullscreen (F5, double-click the picture) now takes the whole monitor: no title bar, frame or taskbar. Leaving it (Esc, F5, double-click) brings the window back.

# 0.174
## Added
- The interface in Serbian, in Cyrillic (Српски) and Latin (Srpski) script: follows the system language, or pick it in Settings → Language.

# 0.173
## Added
- The interface in Ukrainian (Українська): follows the system language, or pick it in Settings → Language.

# 0.172
## Added
- The interface in Brazilian Portuguese (Português do Brasil): follows the system language, or pick it in Settings → Language.

# 0.171
## Added
- The interface in Italian (Italiano): follows the system language, or pick it in Settings → Language.

# 0.170
## Added
- The interface in Spanish (Español): follows the system language, or pick it in Settings → Language.

# 0.169
## Fixed
- Typing or pasting a time with a very long number (such as `18446744073709551615:00`) in the time field is now refused instead of seeking to a wrong place.

# 0.168
## Added
- Settings → Time display writes times the way your editor does: **Default** (`01:05`, `00:01:05.250` when paused), **Premiere Pro** (`00:01:05:12`, drop-frame `00;01;00;02`) or **DaVinci Resolve** (`00:01:05:12`, drop-frame `00:01:00;02`). It applies to the time under the video, the marker and subtitle lists, the In / Out chips and the playhead time Copy puts on the clipboard; frames follow the clip's frame rate (29.97 and 59.94 fps are drop-frame). A clip without a steady frame rate keeps the default style. Files, comments and the markers' Copy and Export keep their own formats.

# 0.167
## Added
- Click the time next to the player to type a time and press `Enter` to go there: `1:05`, `00:01:05.250`, `65.25`, or a Premiere Pro / DaVinci Resolve timecode with frames (`00:01:05:12`, `00:01:05;12` for drop-frame). Right-click the time or press `Ctrl+Shift+C` to copy the playhead's timecode, `Ctrl+Shift+V` to go to the one on the clipboard.

# 0.166
## Added
- Describe with AI works with Google Gemini too: pick Gemini 3.1 Flash-Lite (one of the cheapest models) or Gemini 3.5 Flash in Settings → Describe with AI, and paste a Google API key.
- Settings → Describe with AI has a Get a key button under each key field (Anthropic, OpenAI, Google; Soniox under Subtitles) that opens the page where the key is made, and a saved key has an Add credit button that opens the billing page. A report that says the key was rejected offers Get a key too.

# 0.165
## Added
- The interface in French (Français): follows the system language, or pick it in Settings → Language.

# 0.164
## Added
- A clip with more than one subtitle file (`.ass`, `.ssa`, a Premiere transcript, `.srt`) has a button for each at the top of the subtitle list: pick the file to show, in the window and in fullscreen. frename remembers the pick for that clip, also after a rename, and Describe with AI reads the file shown. A file that is empty or cannot be read is marked.

## Changed
- With several subtitle files, `.ass` is now shown first, then `.ssa`, then the Premiere transcript, then `.srt` (it was `.srt` first). A file that is empty or cannot be read gives way to the next one.

# 0.163
## Added
- The interface in German (Deutsch): follows the system language, or pick it in Settings → Language.

# 0.162
## Added
- Export markers as text: the marker list has Copy and Export… buttons for the open clip (one line per marker in time order, such as `0:41–0:47 [red] — Lion crossing — walks left to right`), and the batch action Export markers to text writes `clip.markers.txt` next to each checked clip. Markers ⇄ comment reads such lines back as markers.

# 0.161
## Added
- Suggest tags for the open clip: a tag button in the corner of the comment box (and `Ctrl+F6`) asks the AI for tags from the folder's list without the batch panel and whatever Settings say. It runs in the same line as every slow run and can be taken back; the suggestions show under the clip's name, and `F6` adds the first, as before. A clip that is already described but has no suggestions is described again to get them.

# 0.160
## Fixed
- Generate subtitles: the file's bar no longer sits at 0 % for minutes and jumps to 100 %. It moves through extracting the audio, uploading and transcribing (an estimate with the time left, which holds back until Soniox is done) and saving, the label names the step, and the batch total moves with it.

# 0.159
## Added
- Subtitle size: Settings → Interface → Subtitle size makes the subtitles under the video and over fullscreen video smaller or bigger (Small, Medium, Large, Extra large).

# 0.158
## Fixed
- Naming the only unnamed marker no longer stops after the first letter, and the clip's comment box keeps the cursor when starred tags appear or go. (If typing into a marker still drops out of the field while the pointer is elsewhere, that is a different cause, still open.)

# 0.157
## Fixed
- Two toggle buttons that are both on, side by side (for example the marker list and ⋯ in the video controls), no longer merge into one blue block.

# 0.156
## Fixed
- Undoing or redoing a marker (add, delete, rename, color, range) no longer reloads the video: it keeps playing or stays paused where it was.

# 0.155
## Added
- Press the lit sparkles or captions button again while its run waits to take it out of the line, or use **Remove** in the list of waiting runs on the running job's page. The strip says how many runs wait.

# 0.154
## Added
- Prepare clips (batch actions, paid services): subtitles and then the description for every checked clip in one run, with one price, one progress and a spending cap in dollars. A clip whose next step could pass the cap is not sent, and the run stops; Run again continues. Each step skips what is already done, so nothing is paid for twice, and a run that stopped remembers the clips it left and offers to check them again.
- After Prepare clips, the result lists groups of similar footage (the same shot: duplicates, re-exports, a camera that did not move), and checks a group's clips in one click for another batch action.

# 0.153
## Added
- Describe with AI and Generate subtitles start for the clip you have open from two buttons in the corner of the comment box, without the batch panel. If something is missing, such as the key, frename says so and opens the settings.
- An action asked for while another runs waits in line and starts when the one before it ends.

# 0.152
## Changed
- A batch action no longer freezes frename: while it runs you can close its panel and keep working, open other clips, tag, rename, comment and mark them.
- A strip above the toolbar of the file list shows the running action, its progress and its cost so far; click it to bring the panel back and Cancel.
- Only the clip the action is working on is held back until its turn ends, and frename says so. If the action stops or some files fail while its panel is closed, the panel comes back with the result. Opening another folder, deleting or moving files, and Undo are still off until the action ends, and Undo starts again from there.

# 0.151
## Fixed
- The update messages "Close the other frename window first", "GitHub did not respond, try later", "no connection", "the folder is read-only", "updates work in the installed version" and "the download stopped unexpectedly" are now translated.

# 0.150
## Fixed
- With markers saved in the comment and comments saved inside the video, deleting markers on a clip that cannot be saved (read-only, open in another app, or its new name is taken) now gets the red ✕ and keeps the deletion, instead of the deleted markers coming back when you reopen the clip.

# 0.149
## Added
- Describe with AI can use ChatGPT with your OpenAI key: Settings → Describe with AI has a second key field, and the model list shows the GPT models next to Claude's. A model whose company has no saved key says "add a key first" and cannot be picked. Errors, the "No key" badge and the out-of-credit message name the right company.

# 0.148
## Fixed
- After a crash, the markers frename could not keep in the comment (two unnamed markers a moment apart, or one with a note next to an AI description) are no longer erased from the video when its edits are restored.

# 0.147
## Added
- Settings work from the keyboard: `Tab` moves a ring through the options and buttons, `Space` picks or presses (a list steps to its next choice), `Enter` presses a button, and `Ctrl+Tab` still changes the page.

# 0.146
## Fixed
- With markers saved in the comment and comments saved inside the video, a clip that cannot be saved (read-only, open in another app, or its new name is taken) keeps its markers: it gets the red ✕, shows them when reopened, and frename saves them when you next leave it.

# 0.145
## Fixed
- The notices "Frame saved", "Marker deleted", "Not saved: …" and "Markers not saved: …" now show in Russian when the interface is Russian.

# 0.144
## Fixed
- After saving a new tag, undoing and redoing it, the tag grid keeps the tags that are not in the folder's tags in their own group under their caption.

# 0.143
## Added
- Describe N unnamed shows what describing all the unnamed markers costs in its tooltip, and with more than 10 markers asks first, naming the count and the price.

# 0.142
## Fixed
- At its narrowest the file list no longer cuts off the buttons under it: the least used ones (locate, recent folders, batch mode) move into a More menu, and Ctrl+R still opens the recent folders.

# 0.141
## Fixed
- The highlight under the pointer on navigation items (Settings pages, the batch action list) and on ghost and icon buttons now shows: it was a near-black veil that could not be seen.

# 0.140
## Fixed
- Shift+Space no longer toggles a tag while a file name is being typed in the file list.

# 0.139
## Fixed
- A clip opened again before its pending save has run keeps the markers it was left with (deleted ones stay deleted), and saving it no longer takes their lines out of the comment.

# 0.138
## Fixed
- Starting a batch job while a marker is being described no longer waits for Claude's answer: it starts as soon as the description has finished reading the clip. Saving or renaming a clip is refused as "still reading the clip" only until then.

# 0.137
## Fixed
- In the batch window's action list and in Settings' navigation, the highlight under the pointer no longer disappears in the 2 px between two items, and in the folded action list a tooltip stays shown while the pointer moves from one icon to the next.

# 0.136
## Fixed
- Linux: the AppImage no longer overwrites the shared GStreamer plugin cache that other programs use; it keeps its own in `~/.cache/frename`.
- Linux: the AppImage starts when the temporary folder is behind a symbolic link.
- Linux: without a home folder, the AppImage keeps its files in `/tmp/frename` instead of the shared `/tmp`.

# 0.135
## Changed
- Settings → Updates on the Mac download and the Linux AppImage now says where new versions come from ("download them from the releases page") with a link to it, and keeps the running version, instead of a disabled Check for updates button.

# 0.134
## Fixed
- After typing in the tag search and toggling a tag with Shift+Space, the keys (Ctrl+C, Delete, the arrows, Space) go to the app again instead of the search box.

# 0.133
## Fixed
- A clip's screenshots (`*.snap.*.jpg`) now follow it when it is renamed, and undo and redo of the rename move them back; a screenshot already under the target name stops the undo instead of being replaced.

# 0.132
## Fixed
- Pressing Enter on a tag that is already saved no longer counts as a step, so Ctrl+Z after it no longer removes the tag from the folder.

# 0.131
## Fixed
- Undo and redo of a rename no longer replace another clip that has taken the old name; the step is refused with a note and stays in the history.
- Undo and redo of a rename move the clip's comment along with it, as they already did for subtitles.

# 0.130
## Fixed
- Dragging a clip out to Premiere is no longer refused with "Not dragged: can't save the file" (nor a false "Not saved" shown) after a tag with a dot, such as v1.2, was saved.
- Dragging works when frename was opened with a relative path (`frename .`, `frename clip.mp4`).
- A very fast drag no longer starts before the press's own save of the open file ran, so Premiere does not get stale metadata.

# 0.129
## Fixed
- Closing the Settings window while the main window is closing no longer stops frename from quitting on the first close, and closing Settings no longer stops a running batch.

# 0.128
## Fixed
- Pressing next or previous quickly while a clip loads no longer makes the switch wait on the newer clip's load.

# 0.127
## Added
- A line under the file name says "All changes saved", or that your changes wait in recovery until you leave the clip.

# 0.126
## Fixed
- The marker list scrolls a far marker fully into view in a long list of long names, also in a narrow panel, instead of leaving it partly out of view.

# 0.125
## Added
- A frame step that takes long (a step back in a heavy 4K clip can take seconds) shows a turning spinner and dims the time beside the controls until the frame shows, so you can tell it is working and need not press again.

# 0.124
## Added
- "Describe with AI" says when it is waiting to send a request again, for example "retrying in 8 s (rate limit)", instead of "waiting for Claude" through the whole wait.

# 0.123
## Fixed
- The time shown beside a paused frame is exact to the millisecond in clips of several hours (it could be a millisecond or two off past about two and a half hours).
- The first frame step back in a clip no longer fails to change the picture after a frame step in the clip before.

# 0.122
## Changed
- In a narrow player, the More menu stays open after you step a frame, so you can click through frames.

# 0.121
## Fixed
- A clip you watched to the end and left again without playing it opens at its in point again, instead of two seconds before it with a "Resumed" note.
- `Home` in the search bar starts a clip over while the "Resumed" note shows, also when a file name is being edited on another row.

# 0.120
## Changed
- Starting a batch job while a marker is being described says the wait is usually a few seconds (it said up to a couple of minutes).

## Fixed
- A save refused because a marker description was still reading the clip says so, instead of only "read-only or in use".
- Describe with AI on a marker no longer skips a description just because the comment happens to end in the same last letters.

# 0.119
## Fixed
- After a clip played to its end, stepping back a frame (or jumping, or clicking the progress bar) and pressing Play goes on from there instead of starting over from 0:00. Play at the very end still starts over.

# 0.118
## Added
- Recent folders: the last ten you opened are under the arrow next to **Open a folder** (or `Ctrl+R`) and on the start screen; click one to reopen it with the clip you had open.

# 0.117
## Added
- Marker list: **Describe N unnamed** names and describes every marker without a name with AI in one click, three at a time; the others wait their turn, **Stop all** stops them, and a name you type meanwhile is kept.

## Changed
- The AI In/Out pill ends in an arrow instead of a check (it applies the suggestion, it is not "done"), and its tooltip says the range is rounded to whole seconds.

# 0.116
## Fixed
- Tag grid: the "+" on a tag that is not in the folder's tags is as easy to read as its name (it was dark grey on the dark chip).

# 0.115
## Added
- A video with a `clip.premiere.json` (the Premiere Pro transcript Generate subtitles writes) and no other subtitles shows its words like a `.srt`: under the picture, in the CC list and in fullscreen, with the subtitles icon and the "has subtitles" filter, renamed with its video, and read by Describe with AI. Lines follow Settings → Subtitles (short line or whole sentence) and start with the speaker's name when the speaker changes.

# 0.114
## Added
- A video with a `.ass` or `.ssa` subtitle file next to it shows its text like a `.srt`: under the picture, in the CC list and in fullscreen, with the subtitles icon and the "has subtitles" filter, renamed with its video, and read by Describe with AI. Styles and effects are not drawn. If a video has several, `.srt` wins, then `.ass`. Generate subtitles skips a video that has only a `.ass`, unless you tick Replace.

# 0.113
## Added
- Describe with AI also suggests which of the folder's tags fit each clip. They show under the clip's name with how sure the AI is; click one, or press `F6` for the first, or Add all (`Shift+F6`). Nothing is added until you do. Turn it off in Settings → Describe with AI.

# 0.112
## Fixed
- Fullscreen: the buttons show their tooltips again, above the picture (they had been switched off there).

# 0.111
## Added
- frename is available as a Microsoft Store package (Windows). It updates through the Store, and on its first start it copies the settings of an installed frename.

## Changed
- Settings → Describe with AI lists only Claude models. The GPT models it offered would have been sent your Anthropic key; a saved GPT choice becomes Claude Haiku 4.5.

# 0.110
## Added
- Settings → Describe with AI → Moments: segments only for what stands out (as before) or covering the whole clip. Only "Only what stands out" suggests an In and Out (the **AI** pill).

# 0.109
## Fixed
- The file search hint is shorter, "Find a file or a comment", so it is no longer cut off in the file list.

# 0.108
## Added
- Describe a marker with AI: ✨ on a marker's row, or `Ctrl+F2` on the marker under the playhead, names an unnamed marker and adds what happens at that moment to its comment, which the marker list now shows under the name. A name you gave stays. One undo takes it back.

# 0.107
## Added
- A clip you open again continues where you stopped watching it, two seconds earlier, also after a restart. A note says so; a click on the note starts it over, and `Home` always goes to the start of a clip. A clip watched to the end starts over, at its in point if it has one.

# 0.106
## Added
- Describe with AI suggests an In and Out for clips with a lead-in or lead-out around the part worth keeping. With the clip open, the suggestion shows as an **AI** pill next to the IN and OUT points; click it to use it. frename never sets them by itself.

# 0.105
## Added
- Step through a clip frame by frame: `Alt+←` / `Alt+→`, or the new buttons next to play, show the previous or next frame and pause there. Hold the key to keep stepping. While paused, the time next to the timeline shows milliseconds (`00:10.250`). It goes by the real frames, so phone clips with a variable frame rate step correctly too.

# 0.104
## Changed
- A file's full name in the file list opens beside the list instead of over the next row, so it no longer covers the file you move to.
- The marker's name over the timeline is now a pill tinted with the marker's color, so it no longer looks like a tooltip when one opens next to it.
- Tooltips show `PgUp` / `PgDn` for the previous and next file, and `Esc` for leaving batch mode.
- The chip you drag over the trash shows in a box like a tooltip's.

## Fixed
- The ✕ on the IN and OUT timecodes and the lock on a file closed by a batch action now have tooltips.

# 0.103
## Removed
- The spending tracker: Settings no longer shows what frename spent or the top-up form, and the batch page no longer shows the estimated credit left. The cost estimate before a run, the cost in the report, and **Add credit** when a service runs out stay.

# 0.102
## Fixed
- The Subtitles / Markers switch above the side list no longer shifts its icons, words and counts when you change the selection.

# 0.101
## Fixed
- A button's tooltip is no longer drawn under the marker's name over the timeline: the tooltip shows whole, on top.
- In fullscreen, the file list and tag cells under the video no longer react to the pointer, so their tooltips do not appear over the picture. Open menus (More, the file filter) now also keep the controls under them from showing tooltips.

# 0.100
## Fixed
- Clicking a subtitle or a marker in its list no longer scrolls the list: it stays where it was, and follows the playhead again once playback moves on.

# 0.99
## Fixed
- Moving markers between the video and the comment no longer leaves two markers on one moment: a comment line for a moment that already has a marker renames it, and more lines for that moment join its text.
- A clip that already has doubled markers is repaired by running either "Markers ⇄ comment" action on it; the result lists the clips where markers were merged. Names that differ are kept as `name — other name`, which reads back as a name and a comment after the next move.

# 0.98
## Fixed
- In fullscreen, buttons no longer show tooltips over the picture: not on the controls bar, not on the ⋯ button, not in the marker list. Outside fullscreen nothing changes.

# 0.97
## Changed
- Describe with AI: frames are chosen where the picture changes the most instead of a fixed interval, and a description's moments now cover only what stands out (a static or uniform clip can get none) instead of always tiling the whole clip, and a moment that only repeats the summary is left out.

# 0.96
## Added
- Your unsaved work on the open clip (tags, comment, in/out points, markers) is saved to a recovery file a second after each change. After a crash, a killed program or a power cut, the next start applies it, opens that clip and says so ("frename closed unexpectedly. Restored your unsaved work on …").
- A clip that changed in the meantime is never overwritten: the message says so and names the folder where a readable copy of your work is kept. Undo history is not restored.

# 0.95
## Fixed
- The marker list and the subtitle list keep their scroll position when you switch fullscreen on or off (the lit marker or cue is brought into view if it would be hidden).

# 0.94
## Added
- Undo (`Ctrl+Z`) and Redo (`Ctrl+Y`) also cover a rename by hand (double-click), the comment (what you type until the box loses the keys is one step), a marker's name (one step per row), and Sync up, Sync down and the lock.

## Fixed
- Two quick moves to other clips, before the video has let go of the first, are two undo steps, not one.
- Dropping a tag chip on 🗑 can be undone.
- `Shift+F2` on a marker another tool wrote without an id says that marker is read-only, not "No marker here".

# 0.93
## Fixed
- In the batch window's action list and in Settings' navigation, the mouse cursor no longer drops to an arrow between two items.

# 0.92
## Fixed
- With markers kept in the comment (Settings → Saving) and comments in text files, markers are written into the comment as you add, rename, recolor, move or delete them, not only when you leave the clip. A comment file that cannot be written marks the file with the red ✕ and is tried again at your next change.
- With markers kept in the comment, a clip whose markers are still inside the video shows them; changing one moves them all into the comment.

# 0.91
## Fixed
- The last marker in the marker list is no longer cut off at the bottom, however long its name is.

# 0.90
## Fixed
- Undo (`Ctrl+Z`) brings back a deleted marker in batch mode, and works while a marker's name is open for editing (the name field closes first).
- A turn of the video is undone in batch mode too.
- `Ctrl+Z`, `Ctrl+Y`, `Ctrl+C` and `Ctrl+V` work on a Russian or any other non-Latin keyboard layout.
- While the comment box has the keys, `Ctrl+Z` no longer undoes marker or tag changes behind your back.
- When Undo steps back to the previous clip (the history is shared by the whole folder), a note says so; Undo again undoes the change in that clip.

# 0.89
## Fixed
- Marker colors are no longer lost when markers are copied into the comment: a line reads `0:41 [red] — Lion` (green has no tag), and reading the comment back gives the same colors. Older lines still read as green.

# 0.88
## Fixed
- The marker list lights a marker only while the playhead is on it; the last marker no longer stays lit until the end of the clip.

# 0.87
## Added
- Spending on the paid services: Settings → Describe with AI and → Subtitles show what frename spent today, this month and since your last top-up. Record a top-up (the amount and the day) and they show about how much is left, marked as an estimate; the batch page shows it before Run and warns when a run costs more, with a button to the billing page. After a "no credit left" stop the estimate reads zero until you record a new top-up.

# 0.86
## Added
- The file search also looks in comments: type a word from a comment and the clips that have it are listed, with the matching line and the word marked under each name. All words you type must be found, in the name or the comment.

## Changed
- The file search matches each word on its own, so `trip goat` no longer needs the two words next to each other in a name.

# 0.85
## Fixed
- Switching from one clip to the next no longer flashes the movie icon between them: the video pane stays empty, then shows the loading spinner.

# 0.84
## Fixed
- A comment you clear no longer comes back when you return to the clip right away.

# 0.83
## Added
- Generate subtitles: choose what is written for each video, **SRT subtitles** (`clip.srt`, as before) and/or a **Premiere Pro transcript** (`clip.premiere.json`, for Import Static Transcript in Premiere's Text panel). The choice is remembered like the other batch options.

# 0.82
## Changed
- The whole main window follows the design system that Settings got in 0.77: one font (Inter, bundled), the same dark surfaces, and icons with tooltips that show their keys instead of emoji buttons.
  - Video: the controls in groups with a time readout, and a timeline with a visible playhead. The subtitle and marker lists get tabs with counts. The rotate buttons are in the new ⋯ menu, which also takes the buttons that don't fit a narrow player, the volume slider included; the wheel over the volume still changes it.
  - The in/out span is a band above the timeline, where the played part no longer hides it, and a line at the top of the marker list.
  - Subtitles in the side list take only the height their text needs.
  - File list: file names in a fixed-width font with small tag chips; the open file is marked by a bar; a clip with subtitles shows the subtitles icon. Tags that do not fit a row become "+2" instead of being cut at the edge, and long names end in "…". While a batch action runs, a line says the list is locked; after a job, each file shows an icon for what happened to it.
  - The file list's filter is a button with a menu: tick several filters, **Show all** clears them.
  - Tags: a checked tag's name is bold; stars are black so they show on every chip color. Tags not yet in the folder's tags are listed first, under a caption of their own, then the folder's tags. The columns no longer jump while you search. The order strip says in words what reordering does.
  - Batch actions: every action has an icon, and the paid ones show who bills them. Each page says what it changes. Run names what it will do ("Move 14 comments"), and when it is off, the reason is shown next to it. A finished job shows its outcome once, the counts as figures, and the files not done as a table.
  - Empty screens say what is missing and offer the button that fixes it, instead of showing a lone symbol.
  - Settings → Subtitles: the cue length comes before the list of languages.
- The main window can no longer be made smaller than 900 × 560.
- Picking another batch action after a job finished now opens it (it used to keep showing the result).
- A double-click to rename a clip no longer loads its video twice.

## Removed
- The batch action "Move in/out points out of file names", which only existed for names written by old versions.

# 0.81
## Added
- Right-click a file in the list, or the open file's name, for a menu: Show in Explorer (the folder opens with the file selected; on Linux the file manager), Copy full path, Copy file name. The keys work without the menu on the open file: `F11`, `Shift+F11`, `Ctrl+F11`. The file's tags are saved first, so what you copy is its final name.
- Select several clips without turning on batch mode by hand: `Ctrl+click` a clip to add it (and the one open before it) to the selection, or drop it if it is already selected; `Shift+click` a clip to select every clip between it and the last one you `Ctrl`-clicked. Either turns on batch mode with exactly that selection checked; `Esc` leaves it, same as clicking ☑ again.
- Batch mode remembers the action you last ran, and its own options (e.g. the subtitle "Replace existing" checkbox, which way in/out points or markers move), and opens with them selected, even after a restart.
- Each folder remembers the clip you were last viewing in it, in its own `.frename` file, so switching between shoots no longer loses your place in the one you switch back to. A renamed clip is still found; if it is gone, the first clip in the list opens instead.

## Changed
- Monochrome tags now use two grays instead of one: a tag you added shows darker, a tag that is not in your list (a stray word from a file name) stays the lighter gray it always was. The two were indistinguishable before.
- Pasting tags onto a clip no longer wipes its comment.
- A rename that would give a clip the same name as another one (or its comment, subtitle or transcript) is refused instead of replacing it, with a note that it was not saved.
- Leaving a clip and moving to the next one before its video has finished loading no longer risks the tag you just set failing to reach the file.

## Fixed
- The volume control no longer disappears when the video panel is narrow: below a width it collapses to its icon, which you scroll to change the volume. The panel can no longer be narrowed past the point where a button would be cut off.

# 0.80
## Changed
- Closing frename, opening another folder, or opening a file outside the current folder now saves the open file's tags, comment and in/out instead of losing them.

# 0.79
## Added
- Settings → In/out points: keep them in the comment, as one line (`In/Out: 00:01:05.250 – 00:02:10.000`) you change with `[` and `]`, or inside the video (the default).
- Batch action "Move in/out points out of file names": moves `in_…` / `out_…` from the names of the checked files to where in/out points are kept now, and says which files kept the points they already had.

## Changed
- In/out points in file names (`in_00_01_05`, `out_00_02_10`) are no longer read or written: they show as part of the name until you run "Move in/out points out of file names". If you kept them in names, Settings now keep them inside the video.
- "Move in/out points" is now "In/out points: comment ⇄ video (XMP)".
- mkv and other formats that cannot hold XMP keep in/out points in `.comment.txt` instead of the file name.

# 0.78
## Added
- Rotate a clip shot sideways: ↺ / ↻ in the video controls or `Ctrl+Alt+←` / `Ctrl+Alt+→`. Only the MP4/MOV rotation flag changes (no re-encoding, comment and markers stay), Premiere Pro shows the clip turned when it imports it (a clip it imported before needs its media cache cleared and a new import), and `Ctrl+Z` turns it back.
- Batch action "Rotate videos": 90° right, 90° left, 180°, or reset to no rotation, for the checked files.

## Changed
- Clips a phone recorded in portrait now play upright instead of on their side.
- Short notes such as "Frame saved" now appear over the picture instead of in the controls bar, and the controls bar is a little tighter.

# 0.77
## Added
- Drag clips from the file list into Premiere Pro, Explorer or other programs (Windows): the clip is saved first, and dropping on a folder copies it. In batch mode a checked file drags all checked files.
## Changed
- Settings is rebuilt: five pages (Interface, Saving, Describe with AI, Subtitles, Updates) instead of one long list, one option per line with a short note, and clear buttons for the API keys.
- Settings closes with its Close button or `Esc`, and `Ctrl+Tab` moves between its pages. It opens on the page that is needed: on Updates when an update is ready, on Describe with AI or Subtitles from those batch actions.
- Settings uses frename's own fonts, so it looks the same on Windows and Linux.

# 0.76
## Added
- Right-click 📂 to pick one clip: its whole folder opens with that clip selected.
- `frename <folder>` or `frename <file>` opens it: "Open with", dropping onto frename.exe or its shortcut.
- The installer adds "Open in frename" to the Explorer menu of folders and videos; uninstalling removes it.

## Changed
- 📂 chooses a folder instead of a file.
- Dropping a folder on the window opens that folder, not the one around it. Dropping several items opens the first folder among them, or else the first file.

# 0.75
## Changed
- Images are no longer opened; frename works with video files only.

# 0.74
## Added
- A UI language, in Settings: follows the system by default, or pick English or Русский. More
  languages ship as they are ready.

# 0.73
## Added
- Ranges: hold `F2` (or 📍) while a clip plays to mark a stretch, or `Alt`+drag on the paused bar. A band above the progress bar shows it; overlapping bands stack.
- Drag the handles at the ends of the current range to change it (`Shift` snaps to other markers and to in/out); drag them together or `Alt`+click the band to make it a single moment again. Click a band to play just that stretch.
- Settings → Markers and ranges: keep them inside the video (XMP) or in the comment, one line each; changing it offers to move the existing ones.
- Describe with AI writes the moments it finds as white "AI" markers in the video (with markers kept in the video); a new run replaces them and leaves your own markers alone.
- Markers ⇄ comment turns the moments of an AI description into white markers, and no longer copies them back as extra lines.
- The color picker shows "AI" (white) apart from the other colors.

## Changed
- The progress bar always has its own row above the buttons.
- The marker label sits over the middle of a range and is cut with "…" to fit the player.
- Marker names wrap in the list and in the name field; a click on a row renames it (no ✎).
- 📍 shows pressed while `F2` is held; holding `F2` no longer opens the marker's name.
- Markers can be edited with the batch panel open when no job runs.
- The comment box fills its space when expanded; ⛶ / ⊡ replace Expand / Collapse.
- The file list keeps the marker count next to 📍 however long the name.

# 0.72
## Added
- Batch action "Generate subtitles": transcribes the checked videos with Soniox and saves a `.srt` next to each, with the audio length and cost shown before you start, and why each video got no subtitles listed afterwards. You need your own Soniox API key.
- Settings → Subtitles: the Soniox API key (kept in the system's password store), the languages spoken in the footage (any language Soniox supports), and short or sentence-long subtitles.

## Changed
- A saved `.soniox.json` transcript is renamed together with its video.

# 0.71
## Added
- Batch action "Describe with AI": Claude watches each checked video (a frame every 2 s, and its subtitles) and writes a one-line summary and time-ranged segments into its comment, after your own text. The panel shows the price and time before it runs; you need your own Anthropic API key.
- Settings → AI: the Anthropic API key (kept in the system's password store), the model (Claude Haiku 4.5, Sonnet 5 or Opus 5, with prices) and the language of descriptions.
- A new run replaces only the AI part of a comment, from its last `AI: ` line to the end; everything above it is kept as it is.
- The batch report offers Add credit when the Anthropic account has no credit left, and Retry for the files that failed or were not reached.
- The comment box scrolls, can be made taller or shorter with the bar above it, and Expand gives it the whole panel.

## Changed
- Batch mode starts with the open file checked.
- The batch progress bar moves while a file is in work (frames read, waiting for Claude) instead of only when it finishes.
- Turning batch mode on or off keeps the file list's scroll position.

# 0.70
## Added
- Markers: `F2` (or 📍) marks a moment of the video, `F2` again names it. Each marker has a name and one of Premiere's colors, and is saved inside the video, where Premiere Pro shows it on the clip after import.
- The marker list (◆, in fullscreen too) shares the side of the picture with the subtitle list, with a tab for each (CC Subtitles, ◆ Markers): click a marker to jump to it or edit it. An empty list has an Add button.
- `Shift+F1` / `Shift+F3` jump to the previous / next marker, `Shift+F2` deletes the marker under the playhead, and dragging the progress bar with `Shift` snaps to markers. Markers show as pins in their colors on the progress bar.
- While the playhead is on a marker, its name becomes the head of its pin above the progress bar, the way a subtitle line shows. Click it to rename the marker.
- The batch report has an Open log button next to the failed files: the log says why each one failed.
- The file list shows 📍 and the number of markers of each file, and the Filter dropdown can show only files with markers.
- Batch action "Markers ⇄ comment" turns comment lines like `03:24 — Take 3` into markers, or copies markers into the comment.

## Changed
- `F12` just saves the current frame as a JPEG next to the video, like VLC: no mark on the progress bar, no time in the comment, and the picture is no longer renamed with the video. Frames saved before stay on disk.
- `F1`, `F3` and `F12` no longer react while `Shift` is held.
- The Filter dropdown moved from the bottom bar into the file search bar.
- In fullscreen the CC button is shown too and opens or closes the subtitle list; before, fullscreen always showed the list.
- A video whose content is not a video (all zeros, as a download that did not finish leaves it) is reported as damaged in the log, not as a format that cannot hold markers.
- Long button labels and file names in the batch panel no longer run past its edge.
- When the video panel is narrow, the progress bar gets a row of its own above the buttons, so it stays long enough to seek.

# 0.69
## Added
- A Windows installer: download `frename-win-Setup.exe` from the release page and run it. It installs without questions, and video plays with nothing else to install.
- Updates: Settings → Updates checks for a new version and installs it with **Update and restart**. frename also checks once a day by itself and puts a dot on ⚙ when an update is ready.
- On first start, the installed frename finds the folder of an older zip version and offers to import your settings and recent folders; Settings → **Import from an old frename folder…** does it for a folder kept elsewhere.

## Changed
- The Windows zip is now a portable frename with video playback built in: unzip and run, no GStreamer to install. It keeps its settings in its own folder and updates itself too.
- The installed frename keeps its settings in `%LocalAppData%\frename`.

# 0.68
## Added
- A setting puts a space after each tag in file names (`Food. Goat. clip.mp4`); names are read the same either way.
- Batch action "Apply tag spacing" renames checked files to the chosen spacing; Settings offer it after the setting changes.

# 0.67
## Added
- A Linux version: one AppImage file from the release page, with video playback built in.

# 0.66
## Added
- Batch mode (☑ in the controls bar): check files in the list (All / Invert) and run an action on all of them, with progress, Cancel and a per-file result — a green or red check box.
- Batch actions: move comments between the video and text files, move in/out points between the file name and the video, tag commented videos, fix tags by priority (tag panel order), and reset cache and reload.
- After switching comment or in/out storage, Settings offer the matching batch action for files already stored the other way.
- A check box turns the "Commented" tag off.

## Changed
- The "Commented" tag is checked when a video gets its first comment and unchecked when the comment is cleared; otherwise it is yours to change, and it is no longer forced back on save. A new one goes last.
- Settings no longer convert the whole folder; batch actions do that.
- Starred tags are filtered by the tag search too.
- The progress bar and subtitle highlight no longer freeze after seeking.

# 0.65
## Added
- While comments are stored inside the video, every video with a comment gets a "Commented" tag in its name, removed again with the comment. The tag's wording is a setting.
- The file list shows the first line of each file's comment under its name.
- Converting a folder shows progress and can be cancelled.

## Changed
- Folders open instantly again with comments stored inside the videos: comments load in the background, with a spinner in the list, and are remembered in the folder's `.frename` file. A file you open always shows its comment right away.
- `.frename` is now TOML, with multi-line comments as plain text. The older JSON files are no longer read.
- The subtitles marker sits on the file name line.

# 0.64
## Added
- Comments can be saved inside the video file (XMP), where Premiere Pro shows them in its Description column and finds them by search. Settings choose this (the default) or a `.comment.txt` next to the video.
- In/out points can be saved inside the video as an Adobe marker, which Premiere Pro turns into a subclip; the file name then carries no in/out. Settings choose this or the file name (the default).
- Settings show which files in the open folder still keep comments or in/out the other way, and convert the whole folder in one click, in either direction.
- Filter the file list to files with subtitles or with a comment. All filters are in one Filter dropdown, with counts.
- Double-click a file in the list to rename it in place: Enter renames, Esc cancels. A name another file already has is refused.

## Changed
- Writing comments or in/out into a video keeps its modified and created dates.
- A video no longer fails to play after it was renamed while open.
- The file list scrollbar no longer covers long names.

# 0.63
## Added
- Subtitles: a `.srt` next to a video is shown under the picture, and over it in fullscreen with a list of every line. Click a line to jump to it; the list follows playback.
- The CC button opens the subtitle list outside fullscreen too.
- The file list marks videos that have subtitles.
- A settings window (gear button): start videos playing when opened, and draw every tag in one neutral color.

## Changed
- The file list shows only videos; subtitles, text files and images are hidden.
- Subtitles are renamed together with their video, undo included.
- Comments are saved as UTF-8 with a BOM, so Windows editors no longer show Cyrillic as garbage.
- The per-file "Paste tags" button is gone; Ctrl+C / Ctrl+V still copy tags.

# 0.62
## Added
- Show only the files that have no tags yet, so a folder can be worked through to the end.
- Each folder now keeps its own tags in a `.frename` text file next to the footage. It travels with the folder and can be edited by hand or by an AI: one tag per line, and the line order is the tag order.
- Search the file list by name, level with the tag search. It matches the name as it is on disk, so the tags already in a name are searchable too, and it narrows the list together with the untagged filter.

## Changed
- Tags belong to the folder instead of being shared by every folder. A folder without a tag file starts from the built-in set.
- iPhone clips recorded at a variable frame rate now play instead of showing an error.
- Tags saved in earlier versions are not carried over: the app database no longer stores tags.

# 0.61
## Changed
- Dragging the panel splitters, moving the window and the volume slider no longer stutter.
- Folders with thousands of files open almost instantly.
- Scrolling and typing stay smooth in large folders.
- A paused video no longer keeps redrawing the window.

# 0.60
## Added
- Initial release. Tag-based video file reviewer for editors: play clips, assign tags, copy tags from previous file, add comments, mark screenshots.
