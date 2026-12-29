# frename UI text, the source language. Every other file under i18n/ has exactly these ids,
# attributes and $arguments (checked by the tests in src/i18n.rs).
# Keys: <feature>-<element>[-<detail>], the feature being the folder under src/features/.

## Language names: the same in every file, each written in its own language.

language-name-en = English
language-name-ru = Русский
language-name-de = Deutsch
language-name-fr = Français
language-name-es = Español
language-name-it = Italiano
language-name-pt-BR = Português (Brasil)
language-name-uk = Українська
language-name-sr-Cyrl = Српски (ћирилица)
language-name-sr-Latn = Srpski (latinica)
language-name-ja = 日本語
language-name-ko = 한국어
language-name-zh-Hans = 简体中文
language-name-zh-Hant = 繁體中文

## Settings window

settings-window-title = Settings
settings-page-interface = Interface
settings-page-saving = Saving
settings-page-ai = Describe with AI
settings-close = Close
settings-apply-note = Changes apply right away. Tab moves between options, Ctrl+Tab between pages.
settings-language = Language
settings-language-system = System ({ $language })
settings-video = Video
settings-video-autoplay = Play videos automatically when opened
settings-subtitle-size = Subtitle size
settings-subtitle-size-small = Small
settings-subtitle-size-medium = Medium
settings-subtitle-size-large = Large
settings-subtitle-size-extra-large = Extra large
settings-timecode = Time display
settings-timecode-hint = How times are written under the video, in the marker and subtitle lists and on the In / Out chips, and the playhead time that Ctrl+Shift+C copies. Premiere Pro and DaVinci Resolve show hours:minutes:seconds:frames at the clip's frame rate; 29.97 and 59.94 fps are drop-frame. A clip without a steady frame rate keeps the default style. Files keep their own formats.
settings-timecode-default = Default (mm:ss)
settings-timecode-premiere = Premiere Pro (HH:MM:SS:FF)
settings-timecode-resolve = DaVinci Resolve (HH:MM:SS:FF)
settings-tags = Tag colors
settings-tags-monochrome = Monochrome
settings-tags-monochrome-hint = Tags you added show in a darker gray, others in a lighter one — no other colors.
settings-file-names = File names
settings-tags-space-after = Space after each tag
settings-tags-space-example = Food. Goat. clip.mp4
settings-tags-space-note = Files keep their names until their tags change.
settings-tags-space-add = Add the space to file names…
settings-tags-space-remove = Remove the space from file names…
settings-comments = Comments
settings-comments-in-video = Inside the video file
settings-comments-in-video-hint = XMP, the Description column in Premiere Pro
settings-comments-text-file = In a text file next to the video
settings-comments-text-file-example = clip.comment.txt
settings-comments-note = Files keep their comments where they are until moved.
settings-comments-move-into-videos = Move comments into the videos…
settings-comments-move-into-text-files = Move comments into text files…
settings-commented-tag = Tag videos with a comment
settings-commented-tag-name = Tag
settings-commented-tag-hint = Checked when you write a comment on a video, e.g. { $tag }.IMG_0424.MOV, and unchecked when you clear it (AI descriptions do not count). Otherwise it is yours to change.
settings-commented-tag-off = Videos with a comment get no tag.
settings-commented-tag-in-out = Not allowed as a tag: an In/Out point. Videos with a comment get no tag.
settings-in-out = In/out points
settings-in-out-in-video = Inside the video file
settings-in-out-in-video-hint = A subclip marker in Premiere Pro
settings-in-out-comment = In the comment, as one line
settings-in-out-comment-example = In/Out: 00:01:05.250 – 00:02:10.000
settings-in-out-note = Files keep their in/out points where they are until moved.
settings-in-out-move-into-videos = Move in/out points into the videos…
settings-in-out-move-into-comments = Move in/out points into the comments…
settings-markers = Markers and ranges
settings-markers-in-video = Inside the video file
settings-markers-in-video-hint = XMP, shown on the clip in Premiere Pro
settings-markers-comment = In the comment, one line each
settings-markers-comment-example = 0:41–0:47 — Lion
settings-markers-note = Files keep their markers where they are until moved.
settings-markers-move-into-videos = Move markers into the videos…
settings-markers-copy-into-comment = Copy markers into the comments…
settings-markers-hint = Points and ranges alike, the moments AI finds too.
settings-updates = Updates
settings-version = Version
settings-release-notes = Release notes
settings-old-title = Settings from an older frename
settings-old-hint = Bring the settings of a frename you ran from a zip folder.
settings-old-scheduled = Settings will be imported when frename restarts
settings-old-not-found = No frename.exe with a frename.db in { $folder }
settings-old-failed = Could not import: { $reason }
settings-old-import-button = Import from an old frename folder…
settings-old-pick-folder = Folder of the old frename (with frename.exe and frename.db)
settings-old-offer = Import your settings and recent folders from { $folder }?
settings-old-offer-yes = Yes: import them.
settings-old-offer-no = No: start fresh.
settings-old-offer-cancel = Cancel: ask again next time.
settings-ai = Describe with AI
settings-ai-key-label = Anthropic API key
settings-ai-key-placeholder = sk-ant-…
settings-ai-key-get = Get a key at console.anthropic.com → API keys.
settings-ai-key-remove-confirm = Remove the saved Anthropic key?
settings-ai-used-by = Used by Describe with AI in batch mode and on markers (✨, Ctrl+F2), when a Claude model is chosen.
settings-ai-openai-key-label = OpenAI API key
settings-ai-openai-key-placeholder = sk-…
settings-ai-openai-key-get = Get a key at platform.openai.com/api-keys.
settings-ai-openai-key-remove-confirm = Remove the saved OpenAI key?
settings-ai-openai-used-by = Used by Describe with AI in batch mode and on markers (✨, Ctrl+F2), when a GPT model is chosen.
settings-ai-gemini-key-label = Gemini API key
settings-ai-gemini-key-placeholder = AIza…
settings-ai-gemini-key-get = Get a key at aistudio.google.com/apikey.
settings-ai-gemini-key-remove-confirm = Remove the saved Gemini key?
settings-ai-gemini-used-by = Used by Describe with AI in batch mode and on markers (✨, Ctrl+F2), when a Gemini model is chosen.
settings-ai-model-option = { $model } (${ $input } / ${ $output })
settings-ai-model-prices = Prices in US dollars per million tokens: input / output.
settings-ai-model-needs-key = { $model } — no { $provider } key
settings-ai-model-label = Model
settings-ai-language-label = Description language
settings-ai-hint = Haiku, GPT-4.1 mini and Gemini Flash-Lite are the cheapest; Sonnet, Opus, GPT-4.1 and Gemini Flash notice more. A model needs the key of its own company.
settings-ai-moments-label = Moments
settings-ai-moments-important = Only what stands out
settings-ai-moments-full = Cover the whole clip
settings-ai-moments-important-hint = Also suggests where to set In and Out (the AI pill next to IN and OUT)
settings-ai-moments-full-hint = A moment for every part, quiet ones too; no In and Out suggestion
settings-ai-tag-suggestions = Also suggest tags from the folder's tags
settings-ai-tag-suggestions-hint = In the same request, the AI says which of the folder's tags fit each clip. A suggested tag is added only when you click it.
settings-subtitles = Subtitles
settings-subtitles-key-label = Soniox API key
settings-subtitles-key-placeholder = Paste the key
settings-subtitles-key-get = Get a key at console.soniox.com. The audio is sent to Soniox.
settings-subtitles-key-remove-confirm = Remove the saved Soniox key?
settings-subtitles-languages-label = Languages
settings-subtitles-languages-locked = Save the key to choose from all the languages Soniox knows.
settings-subtitles-languages-loading = Getting the languages from Soniox…
settings-subtitles-languages-none = None checked: detected automatically.
settings-subtitles-languages-hint = The languages spoken in the footage, as hints.
settings-subtitles-cue-length-label = Cue length
settings-subtitles-cue-short = Short
settings-subtitles-cue-short-hint = One line, up to 8 s
settings-subtitles-cue-sentence = One sentence
settings-subtitles-hint = Used by Generate subtitles in batch mode. The cue length applies to new subtitles.
settings-key-store-windows = Windows Credential Manager
settings-key-store-macos = the macOS Keychain
settings-key-store-other = the system keyring
settings-key-unavailable = The system keyring could not be opened
settings-key-unavailable-hint = It may be locked, or there is none (such as GNOME Keyring or KWallet). Settings checks again each time it opens.
settings-key-save-failed = The key could not be saved. The system keyring may be locked.
settings-key-remove-failed = The key could not be removed. The system keyring may be locked.
settings-key-remove-confirm-hint = You will need to paste it again.
settings-key-remove-ask = Remove…
settings-key-remove = Remove key
settings-key-keep = Keep
settings-key-replace = Replace…
settings-key-hide = Hide
settings-key-show = Show
settings-key-save = Save key
settings-key-get = Get a key
settings-key-billing = Add credit
settings-key-cancel = Cancel
settings-key-saved-in = Saved in { $store } on this computer
settings-key-save-into = Save key keeps it in { $store } on this computer.

## Batch mode

batch-checked-count = { $count ->
    [one] { $count } file checked
   *[other] { $count } files checked
}
batch-no-key = No key
batch-group-move = Move between places
batch-group-fix = Fix names and videos
batch-group-paid = Paid services
batch-reason-none-checked = No files checked
batch-reason-reading = Reading clip lengths…
batch-check-all = Check all { $count ->
    [one] { $count } file
   *[other] { $count } files
}
batch-job-running = running
batch-job-finished = finished
batch-job-stopped = stopped
batch-progress-files = { $finished } of { $total ->
    [one] { $total } file
   *[other] { $total } files
}
batch-time-left = about { $time } left
batch-time-estimating = estimating time…
batch-time-spent = { $time } so far
batch-runs-in-background = You can keep working while it runs
batch-clip-in-work = In use: { $action }
batch-folder-held = Busy: { $action }
batch-indicator-hint = Click for the panel and Cancel
batch-action-prepare = Prepare clips
batch-action-prepare-hint = For each checked clip, in one pass: subtitles (Soniox) when it has none, then the description with AI: a summary, its moments as markers, the comment and tag suggestions. One price, one cap and one progress for all of it.
batch-prepare-step-off = switched off
batch-prepare-nothing = Nothing to do for these clips
batch-prepare-report-cap = Spent { $spent } of the { $cap } cap
batch-option-steps = Steps
batch-prepare-step-subtitles = Make the subtitles first (Soniox)
batch-prepare-step-description = Describe the clips with AI
batch-prepare-cap = Stop spending at
batch-prepare-cap-none = No cap (US dollars)
batch-prepare-cap-invalid = The cap is a number of dollars, like 5
batch-prepare-left = The last run stopped with { $count ->
    [one] 1 clip
   *[other] { $count } clips
} left
batch-prepare-check-left = Check them
batch-prepare-estimating = Working out what each step will do…
batch-prepare-plan-subtitles = Subtitles
batch-prepare-plan-description = Description
batch-prepare-plan-none = nothing to do
batch-prepare-plan-subtitles-line = { $videos ->
    [one] 1 video
   *[other] { $videos } videos
} to transcribe, { $duration } of audio
batch-prepare-plan-description-line = { $videos ->
    [one] 1 video
   *[other] { $videos } videos
} to describe
batch-prepare-resume-note = Each step skips what is already there, so a stopped run is resumed by running it again: nothing is paid for twice.
batch-prepare-run = Prepare { $clips ->
    [one] 1 clip
   *[other] { $clips } clips
} · about { $dollars }
batch-service-prepare = Soniox + { $provider }
batch-prepare-groups-title = Similar footage
batch-prepare-groups-hint = Clips that look like the same shot: duplicates, re-exports, a camera that did not move.
batch-prepare-group-clips = { $count } clips
batch-prepare-check-group = Check these clips
batch-solo-queued = Queued: { $action }
batch-suggest-in-job = A description of this clip is already in the running job, without tag suggestions. Ask again when it ends
batch-suggest-no-tags = No tags in this folder yet to suggest from: add some first
batch-solo-gave-up = Could not get ready
batch-solo-withdrawn = Withdrawn: { $action }
batch-solo-in-work = { $action } is in work. Cancel it from the strip or the job page
batch-waiting-title = { $count ->
    [one] 1 run waiting
   *[other] { $count } runs waiting
}
batch-waiting-remove = Remove
batch-indicator-waiting = { $count } waiting
file-workspace-describe-clip = Describe this clip with AI
file-workspace-subtitles-clip = Generate subtitles for this clip
file-workspace-describe-clip-queued = Describe with AI: waiting for its turn. Click to withdraw
file-workspace-describe-clip-running = Describe with AI: working on it
file-workspace-suggest-tags-clip = Suggest tags for this clip with AI (Ctrl+F6)
file-workspace-suggest-tags-clip-queued = Suggest tags: waiting for its turn. Click to withdraw
file-workspace-suggest-tags-clip-running = Suggest tags: working on it
file-workspace-subtitles-clip-queued = Generate subtitles: waiting for its turn. Click to withdraw
file-workspace-subtitles-clip-running = Generate subtitles: working on it
batch-run-again = Run again on { $count ->
    [one] { $count } file
   *[other] { $count } files
}
batch-result-done = Done: { $total ->
    [one] { $total } file
   *[other] { $total } files
}
batch-result-done-detail = { $changed } changed, { $unchanged } had nothing to change
batch-result-problems = Done with problems: { $failed } of { $total ->
    [one] { $total } file
   *[other] { $total } files
} not done
batch-figure-unchanged = unchanged
batch-figure-not-done = not done
batch-figure-not-reached = not reached
batch-files-not-done = Files not done
batch-table-file = File
batch-table-why = Why

batch-run-move-comments = Move { $count ->
    [one] { $count } comment
   *[other] { $count } comments
}
batch-run-move-in-out = Move in/out of { $count ->
    [one] { $count } file
   *[other] { $count } files
}
batch-run-convert = Convert { $count ->
    [one] { $count } file
   *[other] { $count } files
}
batch-run-rotate = Rotate { $count ->
    [one] { $count } video
   *[other] { $count } videos
}
batch-run-tag = Tag { $count ->
    [one] { $count } file
   *[other] { $count } files
}
batch-run-fix-tags = Reorder tags in { $count ->
    [one] { $count } name
   *[other] { $count } names
}
batch-run-rename = Rename { $count ->
    [one] { $count } file
   *[other] { $count } files
}
batch-run-reload = Reload { $count ->
    [one] { $count } file
   *[other] { $count } files
}
batch-run-export-markers = Export markers of { $count ->
    [one] { $count } file
   *[other] { $count } files
}
batch-service-soniox = Soniox
batch-change-renames = Renames files
batch-change-videos = Writes into the videos
batch-change-text-files = Writes text files next to the videos
batch-change-comments = Writes into the comments
batch-change-subtitles = Writes subtitle files next to the videos
batch-change-records = Changes only frename's own records
batch-option-direction = Direction
batch-option-language = Language
batch-option-tag-suggestions = Tag suggestions
batch-option-described = Described videos
batch-option-subtitled = Subtitled videos
batch-option-subtitles-write = Files to write
batch-option-spacing = Spacing
batch-option-tag = Tag
batch-option-turn = Turn
batch-plan-videos = Videos
batch-plan-length = Length
batch-plan-cost = Cost
batch-plan-time = Time
batch-reason-estimate = Waiting for the estimate
batch-reason-subtitles-no-format = Check at least one file to write
batch-set-key = Set the key…
batch-check-key = Check the key…
batch-subtitles-languages-auto = Detected in each video
batch-action-describe-ai-run-waiting = Describe videos
batch-action-fix-tags-order = Order: as in the tag list, unknown tags first.
batch-action-markers-comment-hint-short = Turns comment lines with a time into markers, or copies the markers into the comment.
batch-action-markers-to-comment-hint = The markers stay; running it again adds nothing twice.
batch-action-rotate-hint-short = Turns MP4 and MOV clips by their rotation flag, without re-encoding.
batch-action-tag-commented-off = Tagging commented videos is off
batch-action-tag-commented-choose = Choose the tag…

batch-title = Batch actions
batch-done-label-changed = changed
batch-done-label-subtitled = subtitled
batch-ai-at-least = at least
batch-cancel = Cancel
batch-stopping = Stopping…
batch-stop-over-budget = Stopped: the next clip could take the run past the { $cap } cap ({ $spent } spent). Raise the cap to do the rest.
batch-stopped = Stopped after { $finished } of { $total ->
    [one] { $total } file
   *[other] { $total } files
}.
batch-close = Close
batch-failed-subtitles = Not subtitled:
batch-written-subtitles = Files written:
batch-table-written = Written
batch-merged-markers = Duplicate markers merged:
batch-table-merged = Merged
batch-describe-files-not-written = Description files (.describe.json) not written:
batch-markers-merged = { $count ->
    [one] { $count } duplicate marker merged
   *[other] { $count } duplicate markers merged
}
batch-add-credit = Add credit
batch-open-log = Open the log

batch-action-move-comments = Move comments
batch-action-move-comments-hint = Moves the comment of each checked file to the chosen place, with the in/out points it holds. Tags and in/out points kept in the video stay where they are.
batch-action-move-comments-into-videos = From text files into the videos (XMP)
batch-action-move-comments-into-text-files = From the videos (XMP) into text files

batch-action-move-in-out = In/out points: comment ⇄ video (XMP)
batch-action-move-in-out-hint = Moves the in/out points of each checked file to the chosen place. The rest of the comment stays where it is.
batch-action-move-in-out-into-videos = From the comments into the videos (Adobe XMP marker)
batch-action-move-in-out-into-comments = From the videos (XMP marker) into the comments

batch-action-markers-comment = Markers ⇄ comment
batch-action-markers-comment-to-markers = Comment lines with a time into markers
batch-action-markers-to-comment = Markers into the comment (a copy: the markers stay)
batch-action-markers-comment-hint = A line like "03:24 — Take 3 — nice light" is a marker at 3:24 named "Take 3" with the comment "nice light"; "0:41-0:47 — Lion" is a marker from 0:41 to 0:47. The name and the comment are split at the first " — " or " -- ", not at a plain " - ". The moments of an AI description ("0:00–0:14 Street.") become white markers and stay in the description. Running either way again adds nothing twice.

batch-action-tag-commented = Tag commented videos
batch-action-tag-commented-hint = Adds the "{ $tag }" tag to each checked video with a comment of yours (AI descriptions do not count) and removes it from those without one. Files whose tag changes are renamed.
batch-action-tag-commented-hint-off = Adds the tag for videos with a comment to each checked video with a comment of yours and removes it from those without one. The tag is turned off in the settings.
batch-action-fix-tags = Fix tags by priority
batch-action-fix-tags-hint = Puts the tags in the name of each checked file in the order of the tag panel, so the higher a tag is there, the earlier it comes in the name. Tags the folder does not know yet come first, as in the tag panel. Files whose order changes are renamed.

batch-action-respace-tags = Apply tag spacing
batch-action-respace-tags-hint-space = Renames each checked file to put a space after each tag, as set in the settings: Food. Goat. clip.mp4.
batch-action-respace-tags-hint-no-space = Renames each checked file to have no space after its tags, as set in the settings: Food.Goat.clip.mp4.
batch-action-respace-tags-status-space = Spacing: a space after each tag
batch-action-respace-tags-status-no-space = Spacing: no space after tags
batch-action-export-markers = Export markers to text
batch-action-export-markers-hint = Writes the markers of each checked file as a text file next to it, clip.markers.txt: one line per marker in time order, like "0:41–0:47 [red] — Lion crossing — walks left to right". A color other than green is in brackets; the comment follows the name. "Markers ⇄ comment" reads such lines back as markers. A file with no markers gets no text file, and a text file from an earlier run is replaced.
batch-export-markers-cannot-hold = This file cannot hold markers
batch-markers-damaged = The file is damaged (a download or copy that did not finish?)
batch-markers-in-use = The file is read-only or in use (open in Premiere?)
batch-export-markers-shared-name-reason = shares { $file } with another clip of the same name
batch-action-reload-files = Reset cache and reload
batch-action-reload-files-hint = Reads the comment and in/out points of each checked file from the file itself again and replaces what the folder remembered for it. Use it after the files were changed in another program. Files whose remembered values were missing or out of date count as changed.

batch-action-describe-ai = Describe with AI
batch-action-describe-ai-run = Describe { $videos } · about { $dollars }
batch-action-describe-ai-estimating = Estimating… { $known } / { $total }
batch-action-describe-ai-none = No videos to describe.
batch-action-describe-ai-hint = { batch-runs-in-background }. Cancel keeps the videos already described; running it again skips them.
batch-action-describe-ai-no-subtitles = Without subtitles (only the picture is described): { $videos }.
batch-action-describe-ai-redo = Redo videos that already have an AI description
batch-action-describe-ai-hint-panel = Describes what happens in each checked video, and when: a summary and time-ranged segments go into the AI description of its comment; your own text is kept. Frames and subtitles are sent to { $provider }, the company of the chosen model.
batch-ai-change = Change
batch-ai-tag-suggestions-off = Off
batch-ai-tag-suggestions-no-tags = On, but this folder has no tags yet
batch-ai-tag-suggestions-on = { $tags ->
    [one] From the folder's { $tags } tag
   *[other] From the folder's { $tags } tags
}
batch-ai-key-missing = Set an { $provider } API key in Settings
batch-ai-key-unavailable = The system keyring could not be opened: it may be locked, or there is none (such as GNOME Keyring or KWallet).
## AI description language names: the Settings picker and { $language } above.

ai-language-same-as-subtitles = Same as subtitles
ai-language-english = English
ai-language-russian = Russian
ai-language-ukrainian = Ukrainian
ai-language-german = German
ai-language-spanish = Spanish
ai-language-french = French
batch-videos-count = { $n ->
    [one] { $n } video
   *[other] { $n } videos
}
batch-minutes = { $n } min
batch-ai-minutes-under = < 1 min
batch-ai-duration-under-minute = under a minute
batch-ai-duration-hours = { $h } h
batch-ai-duration-hours-minutes = { $h } h { $m } min
batch-ai-dollars-under = under $0.01
batch-ai-skip-described = already described
batch-ai-skip-too-long = over 30 min
batch-ai-skip-unreadable = unreadable
batch-ai-skipped = Skipped: { $parts }.
batch-ai-progress-frame = frame { $done } of { $total }
batch-ai-progress-waiting = waiting for { $provider }
batch-ai-progress-saving = saving
# The name of a marker over a pause an AI description found: no speech and nothing new on screen (#680).
batch-ai-pause-marker = Pause
batch-ai-progress-retry-rate-limit = retrying in { $seconds } s (rate limit)
batch-ai-progress-retry-temporary = retrying in { $seconds } s (temporary failure)
batch-ai-stop-no-key = Stopped: no { $provider } API key. Set one in Settings.
batch-ai-fail-no-key = No API key
batch-ai-fail-unreadable = Video could not be read
batch-ai-fail-too-long = The clip is too long for AI (over 30 min)
batch-ai-fail-not-saved = The description could not be saved
batch-ai-describe-file-kept = Kept as it was: this version of frename cannot read it
batch-ai-describe-file-failed = Not written: the file could not be saved
batch-ai-fail-key-rejected = { $provider } rejected the key
batch-ai-fail-no-credit = The { $provider } account has no credit left
batch-ai-fail-network = Network error
batch-ai-fail-timeout = No answer in time
batch-ai-fail-bad-answer = The answer could not be read
batch-ai-fail-cancelled = Cancelled
batch-ai-fail-instructions-too-long = The notes are too long: { $chars } characters, at most { $max }
batch-ai-fail-blank = The video is blank (one flat color, no subtitles): nothing to describe
batch-ai-fail-sexual = The clip shows sexual content
batch-ai-fail-refused = The AI declined this clip under its usage policy
batch-ai-fail-blocked = The AI provider's safety system blocked this clip
batch-ai-stop-key-rejected = Stopped: { $provider } rejected the key. Check it in Settings.
batch-ai-stop-no-credit = Stopped: the { $provider } account has no credit left.
batch-ai-stop-limit = Stopped: { $message }
batch-ai-stop-offline = Stopped: no connection to { $provider }. Run it again to describe the rest.

batch-action-generate-subtitles = Generate subtitles
batch-action-generate-subtitles-install-ffmpeg = to read .mkv, .m2ts, .avi …, install ffmpeg from ffmpeg.org, add it to PATH, restart frename
batch-action-generate-subtitles-replace = Replace existing subtitles
batch-action-generate-subtitles-replace-hint = Transcribes again; costs as shown.
batch-action-generate-subtitles-srt = SRT subtitles (clip.srt)
batch-action-generate-subtitles-premiere = Premiere Pro transcript (clip.premiere.json)
batch-action-generate-subtitles-premiere-hint = In Premiere Pro: Text panel → Transcript → Import Static Transcript.
batch-action-generate-subtitles-privacy = The audio of these videos is sent to Soniox and deleted there afterwards.
batch-action-generate-subtitles-duration-hint = Takes a few minutes per hour of audio. { batch-runs-in-background }. Closing frename stops the run; finished subtitles are kept.
batch-action-generate-subtitles-hint = Transcribes the speech of each checked video with Soniox and saves the result next to it: subtitles (clip.srt), where frename shows them, and/or a Premiere Pro transcript.
batch-subtitles-transcribe = Transcribe
batch-subtitles-transcribe-count = Transcribe { $videos }
batch-subtitles-build-free = Build { $count } (free)
batch-subtitles-nothing = Nothing to transcribe
batch-subtitles-estimating = Estimating…
batch-subtitles-key-missing = Set a Soniox API key in Settings
batch-subtitles-key-rejected = Soniox rejected the key
batch-subtitles-cost-unknown = cost unknown
batch-subtitles-typical-price = { $usd } (typical price)
batch-subtitles-unknown-length = + { $n } of unknown length
batch-subtitles-plan-line = { $videos } to transcribe, { $duration } of audio{ $unknown } · { $cost }
batch-subtitles-already = { $n ->
    [one] { $n } already has subtitles
   *[other] { $n } already have subtitles
}
batch-subtitles-rebuilt-free = { $n } rebuilt free from a saved transcript
batch-subtitles-no-speech-before = { $n } had no speech last time
batch-subtitles-no-audio = { $n ->
    [one] { $n } has no audio
   *[other] { $n } have no audio
}
batch-subtitles-shared-name = { $n ->
    [one] { $n } shares its subtitle name with another video
   *[other] { $n } share their subtitle name with another video
}
batch-subtitles-unreadable = { $n } cannot be read ({ $how_to })
batch-subtitles-shared-name-reason = shares its subtitle name with another video
batch-name-too-long-reason = kept its name: its saved frames, subtitles or transcript would get names too long
batch-not-saved-reason = Not saved: the new name is too long or another file already has it, or this file is read-only or in use
batch-comment-not-in-video-reason = The video or its .comment.txt is read-only or in use (open in Premiere?)
batch-comment-not-written-reason = The comment could not be written: its .comment.txt name is too long, or the file or its folder is read-only or in use
batch-points-not-in-video-reason = The video or its .comment.txt is read-only or in use, or the video cannot hold these points (set an out point after the in point)
batch-subtitles-unsupported-reason = audio format not supported
batch-subtitles-progress-transcribing = transcribing…
batch-subtitles-progress-extracting = extracting audio { $percent } %
batch-subtitles-progress-extracting-unknown = extracting audio
batch-subtitles-progress-uploading = uploading { $percent } %
batch-subtitles-progress-uploading-unknown = uploading
batch-subtitles-progress-transcribing-left = transcribing… about { $time } left
batch-subtitles-progress-saving = saving
batch-subtitles-reason-already = already had subtitles
batch-subtitles-reason-no-audio = no audio
batch-subtitles-reason-no-speech = no speech
batch-subtitles-reason-soniox = Soniox: { $message }
batch-subtitles-reason-unreachable = cannot reach Soniox
batch-subtitles-stop-key-rejected = Stopped: Soniox rejected the key. Check it in Settings → Subtitles.
batch-subtitles-stop-balance-empty = Stopped: the Soniox balance is empty. Top it up at console.soniox.com.
batch-subtitles-stop-budget-used = Stopped: the Soniox monthly budget is used up. Raise it at console.soniox.com.
batch-subtitles-stop-other = Stopped: Soniox refused to go on ({ $error_type }).
batch-subtitles-stop-unreachable = Stopped: Soniox cannot be reached. Check the internet connection.
batch-subtitles-report-spend = Soniox: at least { $duration } · { $usd }
batch-subtitles-report-failed-deletes = { $n ->
    [one] { $n } upload
   *[other] { $n } uploads
} could not be deleted on Soniox (see the log)
batch-subtitles-languages-need-key = Save a Soniox key to choose from all its languages.
batch-subtitles-languages-rejected = Soniox rejected the key.
batch-subtitles-languages-failed = Could not get the languages from Soniox.
batch-subtitles-count = { $n ->
    [one] { $n } subtitle
   *[other] { $n } subtitles
}
batch-subtitles-duration-seconds = { $s } s
batch-subtitles-usd-under = less than $0.01
batch-subtitles-usd-about = about ${ $amount }

## File list
folder-has-subtitles = Has subtitles
folder-closed-by-job = Closed while a batch action changes it
folder-filter-tip = Show only…

folder-search-placeholder = Find a file or a comment
folder-search-comments-loading = Searching comments… { $n } left
folder-search-clear = Clear
folder-all = All
folder-invert = Invert
folder-checked = { $count } checked
folder-outcome-changed = Changed
folder-outcome-unchanged = Nothing to change
folder-outcome-failed = Failed, see the log
folder-rename-error-empty = Name is empty
folder-rename-error-bad-character = Not allowed: \ / : * ? " < > |
folder-rename-error-trailing = Cannot end with a dot or space
folder-rename-error-exists = A file with this name exists
folder-markers-not-saved = Markers not saved: the file is read-only or in use (close it in Premiere, then open the file and leave it again)
drag-out-not-saved = Not dragged: can't save the file (read-only, or open in Premiere)
folder-opening = Opening the folder…
folder-empty-title = No videos in this folder
folder-empty-line = frename shows MP4, MOV, MKV and other video files.
folder-open-another = Open another folder…
folder-no-match = No files match
folder-show-all = Show all
folder-locked = Checks are locked while { $action } runs
folder-checked-hidden = { $count } checked · { $hidden } hidden
folder-checked-hidden-tip = { $hidden ->
    [one] 1 checked file is hidden by the search or a filter; the action runs on it too
   *[other] { $hidden } checked files are hidden by the search or a filter; the action runs on them too
}
folder-outcome-working = Working on it
folder-outcome-not-reached = Not reached
folder-window-empty-title = Open a folder of clips
folder-window-empty-line = Or drop a folder on the window. A right-click on the button opens one file.
folder-window-open = Open a folder…

## Recent folders (the arrow next to the open button, and the empty screen)

recent-folders-tip = Recent folders
recent-folders-title = Recent folders
recent-folders-none = No folders opened yet
recent-folders-not-found = Not found
recent-folders-remove-tip = Remove from the list
recent-folders-clear = Clear list
recent-folders-remove = Remove
recent-folders-keep = Keep
recent-folders-missing-line = Not found. Remove it?
recent-folders-just-now = Just now
recent-folders-minutes = { $count } min ago
recent-folders-hours = { $count } h ago
recent-folders-days = { $count ->
    [one] { $count } day ago
   *[other] { $count } days ago
}
recent-folders-weeks = { $count ->
    [one] { $count } week ago
   *[other] { $count } weeks ago
}
recent-folders-months = { $count ->
    [one] { $count } month ago
   *[other] { $count } months ago
}
recent-folders-years = { $count ->
    [one] { $count } year ago
   *[other] { $count } years ago
}

## File menu (right-click on a file, or F11 / Shift+F11 / Ctrl+F11)

file-menu-show-in-explorer = Show in Explorer
file-menu-show-in-file-manager = Show in file manager
file-menu-copy-path = Copy full path
file-menu-copy-name = Copy file name
file-menu-copied = Copied
file-menu-not-copied = Not copied: the clipboard is not available
file-menu-not-shown = Could not open the file manager

## Title bar

title-bar-minimize = Minimize
title-bar-maximize = Maximize
title-bar-restore = Restore
title-bar-close = Close

## Controls bar under the file list

folder-controls-filter-untagged = Untagged
folder-controls-filter-subtitles = Subtitles
folder-controls-filter-comments = Comments
folder-controls-filter-markers = Markers
folder-controls-scroll = Show the open file in the list
folder-controls-open = Open a folder
folder-controls-batch = Batch actions on checked files
folder-controls-batch-back = Back to the open file
app-bar-single = Single file
app-bar-batch = Batch
folder-controls-update-available = Update available: { $version }
folder-controls-whats-new = What's new in { $version }
folder-controls-previous = Previous file
folder-controls-next = Next file
folder-controls-open-file = Right-click: open one file

## Video

video-controls-back = Back 10 s
video-controls-play = Play
video-controls-pause = Pause
video-controls-forward = Forward 10 s
video-controls-frame-back = One frame back
video-controls-frame-forward = One frame forward
video-controls-set-in = Set the in point
video-controls-set-out = Set the out point
video-controls-screenshot = Save this frame
video-controls-add-marker = Add a marker
video-controls-add-marker-hold = Hold for a range; press again to name it
video-controls-cannot-hold-markers = This file cannot hold markers
video-controls-add-a-name = Add a name
video-controls-rotate-left = Rotate left
video-controls-rotate-right = Rotate right
video-controls-more = More
media-viewer-loading-slow = Waiting for the file… (a cloud file may take a while)
media-viewer-cannot-play = This clip cannot be played
media-viewer-no-picture = This file has no video picture
video-timecode-copied = Timecode copied: { $time }
video-timecode-unreadable = “{ $text }” is not a time in this clip
video-controls-volume-scroll = Volume — scroll to change
rotate-cannot = Cannot rotate: { $reason }
rotate-reason-missing = the file is no longer there
rotate-flag-right = 90° right
rotate-flag-left = 90° left
rotate-flag-half = 180°
rotate-flag-none = none
rotate-now = Rotation: { $flag }
rotate-turned = Turned { $turn } · rotation now { $flag }
rotate-failed = Not rotated: { $reason }
undo-name-taken = Not changed: another file is already named { $name }
undo-name-too-long = Not changed: the names of the clip's saved frames, subtitles or transcript would be too long
undo-file-in-use = Not changed: the file is read-only or in use
undo-tags-not-saved = Not changed: { $why }
undo-file-gone = Not changed: { $name } is no longer in the folder
undo-back-on-clip = Back on this clip (undid the move). Ctrl+Z again undoes its last change.
redo-on-clip = On this clip again (redid the move).
rotate-reason-in-use = the file is read-only or in use
rotate-reason-format = this format has no rotation flag
rotate-reason-damaged = the file is damaged
rotate-reason-no-video = the file has no video track
rotate-reason-matrix = the video has an unusual display matrix
batch-action-rotate = Rotate videos
batch-action-rotate-hint = Changes the rotation flag of each checked MP4 and MOV file; the picture is not re-encoded, and comments, in/out points and markers stay. Premiere Pro is expected to show the clip turned when it imports it. Other formats have no rotation flag and fail. Running it again turns the files again; “Reset” removes any turn, including one a phone recorded, so a phone's portrait clip then plays on its side.
batch-action-rotate-right = 90° right (clockwise)
batch-action-rotate-left = 90° left (counter-clockwise)
batch-action-rotate-half = 180°
batch-action-rotate-reset = Reset: no rotation (0°)
media-viewer-video-subtitle-list = Subtitle list
media-viewer-video-marker-list = Marker list
media-viewer-video-markers-hint = Shift+F1 / Shift+F3 jump between markers; Shift+drag snaps
media-viewer-video-tab-markers = Markers
media-viewer-video-fullscreen = Full screen
media-viewer-video-close-list = Close the list
side-search-tip = Search
side-search-placeholder-subtitles = Find in subtitles
side-search-placeholder-markers = Find in markers
side-search-clear = Clear
side-search-next = Next match
side-search-previous = Previous match
side-search-count = { $shown } of { $total }
side-search-nothing = Nothing found for “{ $query }”
side-search-nothing-clear = Clear the search
media-viewer-video-subtitle-file-unreadable = Could not read this file
# Shown over the picture when a clip opens where playback stopped last time; Home or a click goes to the start.
media-viewer-video-resumed = Resumed at { $time } · Home: start over

## Markers list
markers-in-out = In/out points

markers-empty = No markers yet
markers-add = Add a marker
markers-ai-hint = AI marker: replaced when the AI describes this clip again
markers-keep-color = Keep the color
markers-done = Done
markers-delete = Delete the marker
markers-cannot-hold-hint = Premiere reads markers from MP4 and MOV files. frename cannot save them into a fragmented MOV.
markers-color-green = Green
markers-color-red = Red
markers-color-orange = Orange
markers-color-yellow = Yellow
markers-color-white = White
markers-color-blue = Blue
markers-color-cyan = Cyan
markers-color-lavender = Lavender
markers-color-magenta = Magenta
markers-color-other = Another color
markers-read-only = read-only
markers-name-placeholder = Name
markers-ai-describe = Describe with AI: name the marker and add what happens
markers-ai-stop = Stop describing
markers-ai-describe-unnamed = Describe { $count } unnamed
markers-ai-describe-unnamed-hint = Name and describe every marker that has no name with AI, a few at a time. One request each; a name you type meanwhile is kept.
markers-ai-price-about = about { $dollars }
markers-ai-describe-unnamed-cost = One request each: { $each } a marker, { $total } for all.
markers-ai-confirm = { $count ->
    [one] Describe { $count } marker? One request: { $total }.
   *[other] Describe { $count } markers? One request each: { $total } in all.
}
markers-ai-confirm-unpriced = { $count ->
    [one] Describe { $count } marker? One paid request.
   *[other] Describe { $count } markers? One paid request each.
}
markers-ai-confirm-yes = Describe
markers-ai-confirm-no = Cancel
markers-ai-waiting = Waiting for its turn…
markers-ai-run = Describing { $describing } · { $waiting } waiting
markers-ai-run-last = Describing { $describing }
markers-ai-stop-all = Stop all
markers-ai-describing = Describing…
markers-ai-done = Marker described
markers-ai-nothing-new = The marker already has this description
markers-no-marker-notice = No marker here
markers-ai-no-key = No { $provider } API key: set one in Settings
markers-ai-failed = Not described: { $reason }
markers-ai-failed-unknown = something went wrong
markers-read-only-notice = That marker is read-only
markers-ai-gone = The marker is gone: its description was not added
markers-ai-stopping-for-batch = Stopping the marker descriptions first… This is usually a few seconds.
folder-not-saved-marker-ai = Not saved: the marker description was still reading the clip. Try again in a moment.

## File workspace

file-workspace-search-placeholder = Find a tag — or just type
file-workspace-search-clear = Clear
file-workspace-comment-placeholder = Comment...
file-workspace-comment-collapse = Back to the tags
file-workspace-comment-expand = Expand the comment

## Tag grid

tag-grid-star = Star: keep it at the top
tag-grid-unstar = Unstar
tag-grid-save = Add to the folder's tags
tag-grid-delete = Delete “{ $tag }” from the folder's tags
tag-grid-create = Create “{ $tag }”
tag-grid-dot-not-allowed = Not allowed in a tag: “.”
tag-grid-in-out-not-allowed = Not allowed as a tag: an In/Out point
tag-not-usable = The tag “{ $tag }” cannot be in a file name. Delete it and make one with another name.
tags-not-saved = Tags not saved: { $why }. This change is not kept.
ai-notes-not-saved = Notes for the AI not saved: { $why }. This change is not kept.
# The $why of tags-not-saved, ai-notes-not-saved and undo-tags-not-saved.
tag-file-not-writable = the folder or its .frename file is read-only or in use
tag-file-has-a-mistake = the folder's .frename file has a typing mistake and cannot be read
tag-grid-no-file = Open a clip to tag it
tag-grid-no-tags = No tags yet
tag-grid-no-tags-hint = Type a name and press Enter to create the first one.
tag-grid-group-unsaved = Not in the folder's tags
tag-grid-group-folder = Folder tags
tag-grid-more = +{ $count } more

## Order strip

sync-panel-locked = Reordering below reorders the folder
sync-panel-unlocked = Reordering below changes this clip only
sync-panel-unlock = Unlock
sync-panel-lock = Lock
sync-panel-differs = Order differs from the folder
sync-panel-use-for-folder = Use for the folder
sync-panel-sort-like-folder = Sort like the folder

## File name card

file-name-panel-no-tags = No tags on this clip
file-name-panel-untag = Untag
file-name-panel-clear-in = Clear the in point
file-name-panel-clear-out = Clear the out point
file-name-panel-suggested-in-out = AI
file-name-panel-apply-suggested-in-out = Set In and Out to what the AI suggests (rounded to whole seconds)
file-name-panel-suggested-tags = AI tags
file-name-panel-add-suggested-tag = Add the tag "{ $tag }" ({ $percent }% sure)
file-name-panel-add-suggested-tag-unsure = Add the tag "{ $tag }"
file-name-panel-add-all-suggested-tags = Add all
file-name-panel-add-all-suggested-tags-tip = Add every tag the AI suggests
file-name-panel-tag-ideas = Ideas: { $ideas }
file-name-panel-tag-ideas-tip = Tags the AI noticed that this folder does not have. They are not added.
file-name-panel-saved = All changes saved
file-name-panel-saved-to-recovery = Saved to recovery, applied when you leave the clip

## Updates (Settings)

updates-check = Check for updates
updates-not-installed = Updates work in the installed version
updates-from-store = Updates come from the Microsoft Store
updates-from-releases = New versions: download them from the releases page
updates-open-releases = Open the releases page
updates-checking = Checking…
updates-downloading-named = Downloading { $version }… { $percent }%
updates-downloading = Downloading… { $percent }%
updates-restarting = Restarting…
updates-check-failed = Could not check for updates: { $reason }
updates-update-failed = Could not update: { $reason }
updates-close-other-window = Close the other frename window first
updates-reason-github = GitHub did not respond, try later
updates-reason-no-connection = no connection
updates-reason-read-only = the folder is read-only
updates-reason-not-installed = updates work in the installed version
updates-reason-download-stopped = the download stopped unexpectedly
updates-version-available = Version { $version } is available
updates-up-to-date = frename is up to date
updates-update-and-restart = Update and restart
updates-wait-for-batch = Wait for the batch to finish
updates-current-version = frename { $version }
updates-check-on-start = Check for updates when frename starts
updates-notes-show = Release notes
updates-notes-hide = Hide release notes
updates-notes-all-releases = All releases on GitHub
updates-notes-history = All versions, newest first
updates-notes-update = What you get with { $version }
updates-notes-whats-new = What's new in { $version }
updates-notes-loading = Loading the release notes…
updates-notes-unavailable = The notes of the newest version could not be loaded.
updates-notes-more = Show more

recovery-restored = frename closed unexpectedly. Restored your unsaved work on { $clip } ({ $what }).
recovery-kept = frename closed unexpectedly. Your unsaved work on { $clip } ({ $what }) was not applied: { $why }. A readable copy to retype from is in { $folder }.
recovery-unreadable = frename closed unexpectedly, and a recovery file could not be read. It is kept in { $folder }.
recovery-why-gone = the clip is gone or was renamed
recovery-why-changed = the clip changed after your edits
recovery-why-not-written = a file with that name exists, or the clip is read-only or in use
recovery-tags = { $count ->
    [one] { $count } tag
   *[other] { $count } tags
}
recovery-markers = { $count ->
    [one] { $count } marker
   *[other] { $count } markers
}
recovery-comment = comment
recovery-in-out = in/out points
recovery-edits = edits
folder-frame-saved = Frame saved
folder-frame-not-saved = Frame not saved: the file name is too long, or the folder is read-only
folder-frame-not-taken = Frame not taken: no picture yet. Try again in a moment.
folder-not-saved = Not saved: a file with that name already exists, or it is read-only or in use
folder-not-saved-name-too-long = { $name } kept its name: with the new name, the names of its saved frames, subtitles or transcript would be too long, and they would be left behind under the old one. Use fewer or shorter tags, or a shorter name.
folder-clip-gone = { $name } is no longer there: another program renamed, moved or deleted it, so nothing was saved to it. If it was renamed, open the folder again to find it, then make your change there.
folder-comment-not-saved = The comment on { $name } was not saved: its .comment.txt file could not be written (the file name is too long, or the folder is read-only). Shorten the name if it is long, then write the comment again.
folder-comment-or-points-not-saved = The new comment or in/out points of { $name } were not saved: the file that holds them could not be written (it or its folder is read-only, or it is open in another program). Fix that, then make the change again.
markers-deleted-notice = Marker deleted
markers-not-saved-notice = Markers not saved: the file is read-only or in use
markers-comment-not-saved-notice = Markers not saved: the comment file is read-only or in use
markers-copy = Copy
markers-copy-tip = Copy the markers as text, one line each
markers-export = Export…
markers-export-tip = Save the markers as a text file
markers-export-file-type = Text
markers-exported = Markers saved to { $name }
markers-not-exported = Markers not saved: the file could not be written

batch-option-notes = Notes for the AI
batch-ai-notes-info = Your own notes about this folder's footage, sent with every AI request here: descriptions, tag suggestions and marker descriptions. Saved in the folder's .frename file.
batch-ai-notes-placeholder = e.g. The man who appears most often is Eugene. Mark advertising billboards. Suggest the tag tea wherever you see tea.
batch-ai-notes-hint = Sent to { $provider } with the frames. Names come only from these notes; frename does not recognise faces. Videos already described are skipped: tick Redo to describe them again with new notes.
batch-ai-notes-too-long = The notes are { $chars } characters; the limit is { $max }. Shorten them to run.
batch-ai-notes-too-long-reason = The notes for the AI are too long
batch-option-notes-once = Extra line for this run
batch-ai-notes-once-placeholder = e.g. This clip: the woman in red is Ana
file-workspace-ai-notes-on = Notes on
file-workspace-ai-notes-tip = Notes for the AI go with every AI request in this folder. Edit them in { batch-action-describe-ai } (batch actions): { $notes }
batch-ai-notes-no-subtitles = Your notes seem to be about what is said, and { $videos } have no subtitles: generate them first (Generate subtitles), so the AI can read the words.
