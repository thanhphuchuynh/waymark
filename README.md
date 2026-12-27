<p align="center"><img src="app/src-tauri/icons/128x128@2x.png" width="96" alt="Waymark icon: three stacked stones"></p>

# Waymark

Markdown notes for developers. Plain Markdown, nested notebooks, tags and statuses, fast search, and an MCP server so coding agents like Claude Code can read and write your notes. Local-first, with end-to-end encrypted sync through a folder you already sync (iCloud Drive, Dropbox, Syncthing). On desktop there's no server to run and no account to create. The [iPhone app](#run-on-your-own-iphone) needs your own sync server, and a computer on folder sync has to switch to that server to share notes with the phone.

**Status: alpha.** Desktop (macOS, Windows, Linux), plus an iPhone app you [build yourself](#run-on-your-own-iphone).

## Features

- **Editor:** CodeMirror 6 with Markdown highlighting, live preview, Vim mode, `[[note links]]`, and split panes with tabs.
- **[Tables, diagrams and math](#tables-diagrams-and-math):** tables with keys for editing them, Mermaid diagrams and KaTeX formulas, drawn on your device.
- **Organising:** nested notebooks, tags, statuses (Active / On hold / Completed / Dropped), pins and Trash.
- **Search:** `tag:ops status:active book:Work "exact phrase" -draft`, plus a ⌘K / Ctrl+K palette.
- **Links and history:** see [which notes link to a note](#links-between-notes), [update the links](#when-you-rename-a-note) when you rename one, and bring back an [earlier version](#version-history) of its text. Not in the iPhone app yet.
- **Templates and Today's Note:** [start a note from any note you made a template](#templates-and-todays-note), and open today's note with one shortcut. Not in the iPhone app yet.
- **Reminders and due dates:** [remind yourself about a note](#reminders-and-due-dates), once or on a repeat, and give it a due date.
- **Personal and locked notes:** a [Personal](#personal) section that agents and export skip, and [locked notes](#locked-notes) encrypted with their own password.
- **Images:** paste or drop screenshots. They're stored locally and synced encrypted.
- **Sync:** choose a folder that another app already syncs between your computers. Waymark writes only encrypted files there (XChaCha20-Poly1305, key from your passphrase via Argon2id). Edits from different computers merge automatically (CRDTs, via [Loro](https://loro.dev)). If you lose both your passphrase and your recovery key, your synced notes can't be decrypted, by anyone.
- **Agents:** the `waymark-mcp` server gives agents eleven tools: search, read, create, update, set status, set and clear reminders, set due dates, list notebooks, list tags, list templates. They never see locked notes, and see [Personal](#personal) ones only if you allow it. Notes an agent changed get an amber dot.
- **Import:** bring notes over from [Inkdrop](#from-inkdrop), an [Obsidian vault or Markdown files](#from-obsidian-and-markdown-folders), and on a Mac [Apple Notes](#from-apple-notes).
- **Export:** every note outside Personal that isn't locked or a template, as a `.md` file with YAML frontmatter, in notebook folders. You can export once or keep a folder mirrored. Export is one-way.

## Install

Builds are **not code-signed yet**. Signing costs money every year, and we'll add it once sponsors cover it. Until then:

- **macOS (Homebrew):** a tap is planned; for now use the `.dmg`.
- **macOS (`.dmg` from [Releases](https://github.com/thanhphuchuynh/waymark/releases)):** drag Waymark to Applications and open it. macOS says it can't check the app: close that message, open **System Settings › Privacy & Security**, scroll down and click **Open Anyway**. You only need to do this once per version. If macOS says the app "is damaged", run `xattr -dr com.apple.quarantine /Applications/Waymark.app`.
- **macOS app:** on a Mac, Waymark is a native app (SwiftUI, macOS 15 or newer). Because it isn't signed, macOS may ask once after each update before Waymark can read its saved sync passphrase from the Keychain: choose **Always Allow**.
- **Windows and Linux** use the cross-platform Tauri app.
- **Windows (`.msi` or `.exe`):** if SmartScreen appears, click **More info**, then **Run anyway**.
- **Linux:** use the AppImage (`chmod +x` it) or the `.deb`.

## Import

Bring your notes over from Inkdrop, an Obsidian vault, a folder of Markdown files or, on a Mac, Apple Notes.

- **Mac:** **File › Import…** (⇧⌘I). Each source has its own tab.
- **Windows and Linux:** **Settings › Import**, or "Import Notes…" in the Ctrl+K palette.

You connect or choose a folder, look at a preview, and press **Import**. Nothing is created before that, and the source is only read, never changed.

**The preview** shows the counts and what is already imported. Choose whether the notebooks go inside one named after the source ("From Inkdrop") or at the top level, together with yours of the same name, and whether to **Keep created and edited dates**.

**Import again whenever you like.** Only new notes are added. Notes you already imported aren't updated, and the ones you deleted don't come back. A file you have moved or renamed since counts as a new note, and so does every file when you have renamed the vault's own folder.

**Two folders with the same name count as one:** a file with the same path in both comes in only from the first. Rename one folder before you import it. The preview lists the files that stay out this way, as far as Waymark can tell: when the note that is here has another date and another text. A file of the same folder that you changed since can show there too, for example after a `git pull`: that needs nothing, as notes already here aren't updated. It can't tell for notes imported without **Keep created and edited dates**, and it says nothing of deleted or locked notes, or of two notes that differ only in their pictures.

**When it stops.** You can cancel, or close Waymark in the middle without being asked about the import. It also stops by itself when it would lose something: the disk is full, the folder is gone, Inkdrop is closed. The notes that were made stay, with their images, and importing again goes on from there.

**What didn't come across** is listed at the end under **Things to check**, each with its note's name and most with an **Open** button: images that weren't found, files Waymark doesn't import, notes that couldn't be read. The list is also saved as a note, "Import log <date>", in Inbox (Unfiled on Windows and Linux). If something in it may be private, that note goes into [Personal](#personal). When there was nothing to check, there is no log, but on the Mac **Show Import Log** makes one.

### From Inkdrop

Waymark reads the notes from Inkdrop's own local server, so Inkdrop has to be open on the same computer.

1. In Inkdrop, open **Preferences › Local Server**, turn the server on, set a username and a password, and restart Inkdrop.
2. In Waymark, open the import, choose **Inkdrop**, type the same username and password, and press **Continue**.
3. When the notes are here, turn the server off again in Inkdrop. While it is on, any program on your computer that has the password can read your notes.

**What comes across:** notebooks as they are nested, tags, statuses, pins, dates and images. A tag you don't have yet gets the nearest of Waymark's colours. Links to other notes become `[[note links]]`. Notes in Inkdrop's Trash come only if you tick that box, and go into Waymark's Trash. Inkdrop's templates don't come.

**Your password** is kept in memory only while the import is open. It is sent only to this computer, and only after something at that address has answered as Inkdrop or asked for a password, so a program that has taken Inkdrop's place there could get it.

**If Inkdrop gives no images,** the import stops before the note that needs them and says so. Check Inkdrop and import again; if they still don't come, that import goes on without them. An image that is given up is listed, and the note keeps its link to it. A file that made Inkdrop stop three times isn't asked for again until you open Waymark again, and then only for notes that aren't imported yet.

**Without the server:** export your notes from Inkdrop as Markdown and import that folder. Waymark can't tell that a note from the server and a file from the export are the same, so use only one of the two; the preview tells how many notes may be duplicates.

### From Obsidian and Markdown folders

**What comes across:**

- Folders become notebooks. The files are `.md`, `.markdown` and `.txt`.
- The title is the front matter's `title:`, otherwise the file's name.
- Tags from the front matter, and `#tags` in the text.
- Images, and M4A, MP3 and WAV recordings, up to the [limits](#known-limits-of-import). Like Obsidian, Waymark finds them by name anywhere in the vault. If several are called the same and none is nearer to the note, it takes none and lists it.
- `[[links]]` go to the same note as before, also when its title isn't its file name. So do links like `[Plan](Plan.md)`, if their words are the note's title or its file name. `![[Another note]]` becomes a link.

**What doesn't:**

- Other front matter, such as `aliases`, stays at the top of the note as a `yaml` block. Waymark doesn't use it.
- `[[Note#Heading]]`, `[[Note|other words]]` and `[other words](Note.md)` stay as they are and open nothing.
- What plugins make (Dataview, Templater and others) stays as the text it is in the file.
- PDFs, canvases and other files aren't imported. The link stays, and the file is listed.
- HEIC, TIFF, BMP and SVG images become JPEG, or PNG for SVG, on the Mac. On Windows and Linux only the SVGs from Inkdrop are converted; the others are listed and the link stays. An SVG that shows another picture file is listed everywhere.
- `.obsidian`, `.trash` and other hidden folders, and symbolic links, are left out.

**Single files:** **Choose Files…** adds `.md`, `.markdown` and `.txt` files without a preview, to the selected notebook on the Mac and to Unfiled on Windows and Linux. On the Mac you can also drop them on the note list. The title is the front matter's, otherwise the first heading, otherwise the file's name. Its images come only from the file's own folder. On the Mac an alert says what to check, and an import log is made only when there is more than fits in it. Adding a file twice makes two notes, so after a stop choose only the files that are missing.

### From Apple Notes

Only on a Mac.

**Before you start.** Notes that are only on your iPhone ("On My iPhone") aren't on the Mac: move them to iCloud first. Password-protected notes are skipped, even while unlocked: remove the lock first (in Notes, the note's lock menu › Remove Lock).

**Permission.** macOS protects Notes' data, and may ask to let Waymark "access data from other apps". If it refuses, open **System Settings › Privacy & Security › Full Disk Access**, turn on **Waymark**, and choose **Try Again**. Because the app isn't signed, you may be asked again after an update.

**Preview** also says how many locked notes will be skipped, and lets you **Include Recently Deleted** (those go to Waymark's Trash).

**What comes across:**

- Folders become notebooks with the same nesting (one per account if you have more than one). Pins, dates and `#tags` are kept.
- Formatting becomes Markdown, including checklists with their ticks. Tables become Markdown tables.
- Photos, scans and drawings become images; HEIC and TIFF become JPEG.
- Recordings become cards you can play on the Mac and iPhone.
- PDFs and other files are **not** imported. They are listed, as is anything else that couldn't be converted.

In the Tauri app's preview (Windows, Linux), lines typed one under another show merged into one paragraph; the text itself keeps the line breaks.

**If reading fails,** or if you'd rather not give permission: on macOS 26 or later, export from Notes with **File › Export as › Markdown** and import that folder on the **Markdown files** tab. Folders and checklist ticks may be lost on the way, and the two routes don't recognise each other's notes, so using both can duplicate them.

**Check against your own notes.** The reader follows an undocumented format, so check it once: open **File › Import… › Apple Notes**, stop at the preview, and compare the note and folder counts with Notes. Then import and spot-check a checklist, a table, a scan and a recording.

### Known limits of import

- A note can be up to 10 MB; a larger one is listed. Of folders inside each other, those below the 64th are listed. A folder with more than 200,000 files or 1 GB of text isn't imported at all.
- An image can be up to 20 MB, a recording up to 200 MB. A photo that the Mac converts and that is larger as a JPEG comes in smaller, with 4096 pixels on its longer side.
- Each note and image is safely on the disk before the next one starts. On one Mac, 10,000 short notes without images took about a minute and a half; with an image in every note, 5,000 take about four minutes.
- After a large import, the next [sync](#where-your-data-lives) uploads all the new notes and images.
- Two computers that import the same source before they have synced both add it, and you have every note twice.
- Two notes may have the same title. A `[[link]]` then opens one of them, and the title is listed.
- On Windows and Linux, Settings stays open while an import runs, so you can't work in Waymark meanwhile. Drawings from Inkdrop show at twice their size there.
- On the Mac nothing shows that single files are still coming in.
- The import log holds the first 2,000 things to check.
- The iPhone app can't import.

### Check import by hand

The tests use a made-up Inkdrop, made-up folders and a made-up Apple Notes store. Check these with real ones, in a Waymark vault you can throw away:

**A real Inkdrop**

- The preview names Inkdrop's version, and its counts are Inkdrop's own, with and without the Trash. Inkdrop's templates aren't among the notes.
- A wrong password, and the server turned off: the message says what to do.
- Quit Inkdrop in the middle, open it and import again: every note is there once, with its images.
- Copied note links open their note. A pasted image and a drawing look as they do in Inkdrop, and the tags have the nearest colours.
- Export the notes as Markdown and import that folder into another vault: they come in with their images.

**A real vault, a large one if you can**

- Compare the counts, and ten notes with images and links, side by side.
- Watch the time and the memory in Activity Monitor or the task manager. On the Mac, type in a note meanwhile.
- A vault in iCloud Drive with files that aren't downloaded; one with images called the same in two folders; one that uses Obsidian's "Relative path to file" links.
- Diagrams and formulas that were saved as SVG.
- The same vault, with an accent in its name (“Café”), imported again on a second computer that syncs with the first: nothing is new.
- Afterwards the vault's folder is as it was (`git status`, if it is in git).

**Mac**

- iPhone photos: upright, and HDR ones not too dark or pale; also a note with many of them.
- Quit Waymark, close its window and log out in the middle of an import: it goes quickly, and the import log is there afterwards.
- Cancel and Esc while it reads and while it imports.
- Drop some files on the note list, one of them not text.

**Windows**

- The folder dialog, a path of more than 260 characters, a junction, and OneDrive files that are only online.
- A firewall that asks about Inkdrop's port.
- Close the window in the middle of an import: the log is there afterwards.

**Linux**

- The folder dialog, `Plan.md` beside `plan.md`, and a file name that isn't UTF-8.

**Both apps**

- All three steps with the keyboard alone, and with VoiceOver, Narrator or NVDA, or Orca.
- The screens beside the mockup (`docs/design/waymark/MacImport.dc.html`); on the Mac also in light mode.

## Text in images

On the Mac and iPhone, Waymark reads the words in your images with Apple's Vision, on the device: when you paste, drop or import one, when one arrives through sync, and at launch for any it hasn't read. The text is stored in the note and syncs with it, so another device doesn't read it again. Reading it doesn't move the note to the top of the list.

- **Search** finds these words, and a result that matched only there says **Found in image**. Agents get the text too, under a "Text in image" heading when they read the note.
- **Live Text:** drag over an image in a Mac note to select the text in it. Right-click for Copy, Look Up and Translate, plus **Search Waymark**, **Copy All Text in Image** and **Open Image**; press Space for Quick Look. On the iPhone, press and hold the text to select it, or press and hold elsewhere on the image for **Copy All Text**.
- **Viewer:** click or tap an image to see it large, with its text listed line by line and **Copy Text**. On the Mac it's a panel beside the note that also outlines the line you point at, and has **Insert into Note** and **Open in Preview**.

## Recordings

Record into a note on the Mac (⌥⌘R or the **Record** button in the toolbar) or the iPhone (the **Record** button in the bar above the keyboard; there's no hardware-keyboard shortcut). The words appear as you speak, and **Stop** puts a card in the note where you pressed Record. A recording is one Markdown line, `![title](wm-audio://…)`, stored as AAC in M4A (mono, 64 kbps, about 29 MB an hour).

**Playing.** Open a card to see the transcript with the spoken word highlighted; click or tap a word to jump there. Skip back or forward 15 seconds, play at 0.75× to 2×, **Copy Transcript** or **Insert into Note**. On the Mac, Space plays and pauses while the panel has focus. You can't play a recording while you're recording.

**Search and agents.** Transcripts are searched like note text (**Found in recording**), and agents get them under a "Transcript" heading.

**Permissions and language.** The first recording asks for the microphone and speech recognition. Without speech recognition you still get the audio, just no transcript. The language is your system's until you pick another in **Settings › Recording** or while recording.

**On this device only.** Audio is never sent to a server to be transcribed. If the language isn't available on the device, the recording is saved without a transcript. If it only needs a download (macOS and iOS 26), Waymark offers it, and the system fetches it from Apple. A card with no transcript has a **Transcribe** button for later.

**Interrupted recordings.** If Waymark crashes or is closed by iOS while recording, the next launch puts what was recorded in a new Inbox note, "Recovered recording <date>". If the microphone is disconnected and no other input takes over, recording stops and the audio is kept. On the Mac, quitting while recording asks first, then saves the recording into its note.

**On the iPhone,** recording carries on with the screen locked or another app in front. After a call, it resumes into the same recording if iOS allows; otherwise it stops and keeps the audio. If Waymark was in the background, the whole recording is transcribed after you press Stop.

### Known limits of images and recordings

- The Mac app isn't signed, so macOS may ask for the microphone and speech recognition again after an update.
- The Tauri app (Windows, Linux) only searches this text: it doesn't read images, record, play recordings or show transcripts.
- You can't add an audio file by dropping it into a note.
- Search doesn't highlight the matched words on an image.
- While recording, Waymark also keeps an uncompressed copy for crash recovery, about 350 MB an hour, deleted when you stop.

## Tables, diagrams and math

Your note stays plain Markdown, and everything is drawn on your device, with no network. **The iPhone app shows tables, diagrams and formulas as text for now.**

**What you write.** A table: cells between pipes, with a row of dashes under the header. A diagram: a code block named `mermaid`. A formula: `$a^2$` in a line, or `$$…$$` on lines of its own. A diagram or `$$` formula is drawn once it is closed.

**Dollar signs.** A formula's `$` stand at the edges of words, with no space just inside. So `$5 and $10` stays text, and so does `$HOME/$USER`. Put the whole expression between them: `$10^6$`, not `10$^6$`. To keep something as text, put it in backticks.

**On the Mac** they are drawn in the editor. Click one (or move into it with the arrows) to see and edit its source; a link in a cell needs a second click. A diagram shows **Show source** above it, and is redrawn shortly after you stop typing. A broken diagram or `$$` formula shows its source with the error under it; a broken `$…$` turns red.

**On Windows and Linux** tables, diagrams and formulas are drawn in **Preview**. The source editor stays text, but has the table keys and commands.

**Editing a table.** **Tab** and **⇧Tab** go to the next and previous cell; Tab in the last cell adds a row. **↩** or **⇧↩** adds a row below. ↩ in an empty last row removes it and leaves the table. ⌥↩ (Alt+Enter) is a plain line break. In Vim mode the keys work while inserting. When you leave a table you changed, its columns are lined up; ⌘Z takes that back.

- **Mac:** **Format › Insert Table** (⌥⌘T) makes three columns, a header and two empty rows. **Format › Table**, also on right-click in the row you're in, has Add Row Above, Add Row Below (⌥⌘↓), Add Column Left, Add Column Right (⌥⌘→), Align Column, Delete Row, Delete Column and Line Up Columns (⌥⌘L).
- **Windows and Linux:** in the Ctrl+K palette: **Insert Table**, **Add Table Row Above** / **Below**, **Add Table Column Left** / **Right**, **Align Table Column Left** / **Center** / **Right**, **Delete Table Row** / **Column** and **Line Up Columns**.

### Known limits of tables, diagrams and math

- A table inside a list or a quote stays text (Preview draws it, but the table keys don't work there). Over 200 rows, a table is never drawn as a grid on the Mac, and never lined up; on the Mac, one with too many columns for the window shows its source.
- In the Mac grid, formulas stay as text and images and recordings show as "[image]" and "[recording]". Cells beyond the header's columns show on the Mac; Preview leaves them out.
- Two devices changing one table before they sync can leave it broken, or put a figure in the wrong cell: when one of them deletes a row or a column or sets a column's alignment, or when the table has no pipes at the ends of its lines or only single dashes under the header. For example, one device deletes a column while the other changes 100 to 1000 in it: the 105 in the next column can become 1005, and nothing looks broken. What one device writes in a row that the other deletes ends up behind the row above. If that was the first row, the whole table shows as plain text until you take those words out of the line of dashes. Look over such a table after a sync. A short row may get one extra empty cell.
- A table you typed can stay ragged until you next edit it (after Replace All or a sync, for example). One with an unusual line break (⌃↩ on the Mac) is never rewritten.
- A diagram is a picture: its links can't be clicked, and it can't hold images. Mermaid's math and hand-drawn plugins and icon packs aren't included. One that takes over 5 seconds isn't drawn, and several slow ones hold up the next note's. On the Mac, one with so much in it that the app would stand still whenever it shows isn't drawn either, such as a Sankey diagram with thousands of links.
- Some text still reads as a formula, such as `$HOME/$_` or `giá $5, tức 120k$`: use backticks.
- VoiceOver on the Mac reads the Markdown, not the grid. The note list shows a table's pipes. With Quick Note in front, **Format › Table** is on or off according to the note behind it.
- Windows and Linux: a very wide `$…$` is cut off, hundreds of formulas make typing in Preview lag, and Tab with the `[[` list open in a cell leaves the editor.

### Check tables, diagrams and math by hand

- **Mac:** with the network off, look at each kind of block, closed and open, light and dark, at each line width, and resize the window by its edge. Click into each, see the caret over an open table, drag-select across a table and a diagram, and use ⌘F on a word in a closed table. Type Vietnamese or Japanese in a cell, with Tab and ↩ in the input method's list, also with macOS's inline predictions on. Fill a new table with Tab and ↩ only, leave it, and press ⌘Z. Try each menu item from the menu bar and by right-click. Try a wide table, a table beside an image, a note ending in a table, and an agent's edit in a table (Keep). Try ⌘B and ⌥⌘T in Quick Note in front of a note, and switch between two windows. Type in a long note with many tables and diagrams.
- **Windows and Linux:** with the network off, open Preview on a note with each kind of block: everything is drawn (this hasn't been tried in the Windows or Linux web views yet). Try the table keys and palette commands. On Linux, type with Telex, and press Tab or Enter right after a word.
- **Locked notes:** lock a note whose diagram holds a word found nowhere else, then lock all (**Lock Now**) and search the data folder and the app's cache and web data folders for that word. Nothing should turn up. Unlock: the diagram is drawn again.

## Reminders and due dates

A **reminder** tells you when to come back to a note. A **due date** says which day it has to be done. A note can have one of each.

**Setting a reminder.** ⇧⌘R (Ctrl+Shift+R on Windows and Linux), or **Remind Me…**: on the Mac in the Note menu, the toolbar or a note's right-click menu; on the iPhone in the note's menu or by pressing and holding a note; in the Windows and Linux app in the panel beside the note. Pick **Later today**, **Tomorrow**, **This weekend**, **Next week** or your own date and time, a repeat, and an optional message of up to 200 characters. The note then shows a chip such as "Fri 26 Dec, 18:00 · every week"; click it to edit, or × to remove.

**Setting a due date.** ⇧⌥⌘D (Ctrl+Shift+Alt+D), or **Due Date…** in the same menus. In the Windows and Linux app it's the **Due date** field in the panel beside the note. **Remind me at 09:00 that day** also sets the note's reminder; moving the due date moves that reminder, but never one you set by hand. The due chip is amber on the day and red after it, until the note is Completed or Dropped. Note lists can sort by **Due Date**, and status lists can **Group by Due Date**: Overdue, Today, This week (the next 6 days), Later, No due date.

**Repeats** are every day, every weekday (Monday to Friday), every week, every month or every year. A monthly reminder set for the 31st fires on the last day of shorter months, and on the 31st again when there is one (29 February works the same way for yearly ones).

**Travelling.** A reminder keeps its clock time in the time zone where you set it, also across daylight-saving changes. Elsewhere it is shown, and fires, converted: 18:00 set in Berlin shows as 12:00 in New York. A due date is just a day.

**Done and Snooze.** The **Reminders** list in the sidebar has Overdue, Today and Upcoming. Done and Snooze (10 minutes, 1 hour, tomorrow 09:00) are on its rows (Mac: right-click; iPhone: swipe) and, on the Mac and iPhone, on the notification. Done finishes one occurrence, so a repeating reminder carries on. Both sync: a Done on one device stops that occurrence on the others, and takes its notification down once they have synced and Waymark has run there.

**Missed reminders** stay under Overdue until you act on them. Only the newest missed occurrence is listed, with "missed N times" for the older ones. When Waymark starts (and, on the Mac and iPhone, on waking or returning to it) one notification says how many are overdue.

**Notifications** are made on your device; no server sends them, and they work offline. The Mac and iPhone ask for permission when you set your first reminder. If you refuse, the reminder panel says "Notifications are off for Waymark" and reminders still appear in the list.

**Moving a note to the Trash removes its reminder;** restoring the note doesn't bring it back.

**Search** with `due:overdue`, `due:today`, `due:week` (the 6 days after today), `due:any`, `due:none`, and `remind:overdue`, `remind:today`, `remind:upcoming`, `remind:any`.

**Agents** can use `set_reminder`, `clear_reminder` and `set_due`; search results and note reading show both. An agent's change marks the note. In the Mac and iPhone apps it is also listed for review and can be undone; the Windows and Linux app has no review or Undo.

### Known limits of reminders

- The Windows and Linux app only notifies while it is running. Clicking its notification opens the note; Done and Snooze are in the list. It repeats the overdue summary at every start, and doesn't tell you if your system has notifications turned off.
- On the Mac and iPhone the next 8 occurrences of each reminder, and the 60 soonest in all, are scheduled with the system; later ones are scheduled the next time Waymark runs.
- Notification delivery from the unsigned Mac app while Waymark is closed hasn't been checked yet (see below). There is no fallback if macOS refuses it.
- A locked note's reminder message isn't encrypted, but its notification shows only the title and "Locked note".

### Check reminders by hand

The automated tests never post a real notification.

- **Mac:** allow notifications, set a reminder a few minutes ahead, quit Waymark and wait: the banner appears. Try **Open**, **Done**, **Snooze 10 Minutes**, **Snooze 1 Hour** and **Tomorrow 09:00** from it.
- **iPhone:** set a reminder, swipe Waymark away, then press **Done** (and, with another reminder, a Snooze) on the banner. Reopen Waymark: the change is there.
- **Windows and Linux:** with Waymark running, click a reminder notification: the app comes forward with that note. On Windows this works only while the toast is on screen; on Linux it depends on your notification server.

## Links between notes

Write `[[Title]]` in a note to link to the note with that title. Each note shows what points at it:

- **Linked from N notes:** notes with a `[[link]]` to it. Capital letters and spaces around the title don't matter. Links inside code don't count.
- **Mentioned without a link · N:** notes that say the title in plain text, as a whole word or phrase, but don't link to it. **Link** turns the first such mention in that note into a link.

Each card shows the note's title, notebook, date and the line with the link or mention. Click it to open the note. Notes in the Trash are left out.

**Where to find it.** On the Mac it is under the note's text: you can fold it, and ⌘-click opens a card in a new tab. It is hidden when there is nothing to show. In the Windows and Linux app it is in the panel beside the note, on the **Outline** tab, under the headings, and says "No notes link here yet" when empty. The iPhone app doesn't have this list yet.

### When you rename a note

On the Mac, Windows and Linux, a bar under the title asks about the links to the old title: "3 notes link to “Old”." It comes when you leave the title, not while you type or when you only switch to another app.

- **Update Links** makes every `[[Old]]` in your notes and templates say the new title. The notes that change get a new edit date, so they come first in a list sorted by it. The bar then says how many links changed and offers **Undo** for 10 seconds. Undo keeps what you typed since. Later, the [version history](#version-history) of each changed note has the text from before.
- **Not Now** leaves the links as they are; they stop counting for this note. A question about another note takes its place, and closing the window ends it.

**What stays as it is:** links inside code, `[[Old|other text]]`, `[[Old#Heading]]`, and links in locked notes and in the Trash.

**The setting** is **Settings › Editor › When renaming a note**. In the Windows and Linux app the Ctrl+K palette has it too. It syncs.

- **Ask** shows the question. This is the default.
- **Always update** changes the links without asking, also when you close the window with the cursor still in the title. The bar shows what changed, with **Undo**.
- **Never** leaves the links alone and doesn't ask.

**On the iPhone** no question comes yet, and the setting isn't there. A rename leaves the links as they are, unless you chose **Always update** on a computer: then the iPhone changes them too, once you open another note, and doesn't tell you.

**Agents:** a rename through `update_note` changes no links, whatever the setting. The answer says how many notes still link to the old title, counting only notes the agent may read.

### Known limits of links

- A title needs at least 3 characters to have mentions, and can't contain `[` or `]`.
- Titles made only of emoji or signs never have mentions. Chinese and Japanese titles are found only between spaces or punctuation.
- Text inside another link, a web address, a file name or code isn't counted as a mention.
- At most 200 mentions are listed; the count then says "200+". The first 20 cards of each list show until you choose **Show all**.
- `[[Title|other text]]` and `[[Title#Heading]]` don't count as links to Title, and a rename doesn't change them.
- Two notes with the same title both show the links to that title.
- A locked note is never listed as a link or mention in other notes. Others can still link to it.
- Links in locked notes are not checked or changed when you rename a note, not even while they are unlocked. Look through them yourself.
- A title that is empty or has `[`, `]`, `` ` `` or `|` can't be linked to. Nothing is offered until you change the title again; the question is then about the title from before.
- If another note still has the old title, nothing is offered: the links stay and lead to that one.
- `[[Old]]` written on another device before it learned of the rename stays.
- If two devices rename the same note before syncing, the links can end up with both titles together, like `[[New ANew B]]`. Fix those by hand, or restore the note's earlier version.
- When you rename a Personal or locked note, its new title goes into the ordinary notes that link to it, which agents and the export can read.

## Version history

Waymark keeps the earlier versions of a note's text, so you can read one, copy it or bring it back.

**Opening it.** On the Mac: **Version History…** (⌥⌘Y) in the **Note** menu, or in the toolbar's **More** menu. In the Windows and Linux app: **Version History…** in the panel beside the note, or in the ⌘K / Ctrl+K palette; it isn't offered for a note in the Trash. The iPhone app doesn't have this screen yet.

**Versions** are listed by day, newest first. Each shows its time, who made it ("You on <computer>", an agent, or "Imported from …") and how many lines changed. Edits close together make one version. A new one starts after a pause of more than 5 minutes, on a new day, when another computer or an agent takes over, and at a restore or an update of links. An agent's versions have an amber mark.

Pick a version to read it. **Highlight changes since this version** shows what has been added and removed from then to now. **Copy Text** copies it. 200 versions are listed at first; **Show older versions** gets more.

**Restoring.** **Restore This Version** makes that text the note's text again. The text it replaces stays in the history, so nothing is lost: restore it the same way, or press ⌘Z (Ctrl+Z) in the note right away. Title, tags and status don't change.

### Known limits of version history

- Text written before this version of Waymark shows as one entry, "Earlier".
- Edits from an older Waymark have no time or computer of their own.
- Times are exact to about a minute, and follow each computer's own clock. If one computer's clock is ahead, edits made after its own can't get an earlier time, on any device: until the real time catches up, a day of them can show as one version. The note's text is safe, but the texts in between can't be restored.
- Only the text has a history, not the title, tags or status.
- A locked note's history opens only while it is unlocked.
- Each note keeps the names of the computers that edited it. They sync encrypted with the note, and the export leaves them out.
- Agents can't read the history.
- If you restore or rewrite most of a long note while another device edits the same paragraph, that edit can land on the wrong line.

### Before you update from v0.1.0

This version also fixes ways that sync could lose changes.

- **Update Waymark on every device before they sync again.** Each device has to run this version to repair its own record of what it has sent, above all the one that imported from Apple Notes. A v0.1.0 device can't join some sync folders at all.
- **Update `waymark-mcp` before you lock notes.** An old one can leave removed text in the search index.
- **Let every device finish syncing before you remove one.** In a sync folder, changes from the removed device that haven't arrived yet can be lost. With a sync server that hasn't been updated, the device is signed out only after its notes are saved.
- A change can wait for a file from another device, so a note or notebook may be missing for a while. Waymark doesn't say so on screen.
- If one device renames a note while another locks it, the old title shows until you **Remove Lock**.

### Check links and history by hand

The automated tests don't click through these screens.

- **Mac, links:** look under an empty note, a one-line note, a long one and one ending with an image or a recording: the list sits below the text and never covers it. Press ⌘A then ⌘C: only the note's text is copied. Click a card, ⌘-click one, press **Link**, fold the list, switch notes and come back. Check the pointer over the list, VoiceOver, Find, Quick Note, light and dark, and each line width.
- **Mac, history:** edit, let an agent edit through `waymark-mcp`, edit again: three versions, the agent's in amber. Restore the first, then press ⌘Z: the later text is back. Type and press ⌥⌘Y at once: the new text is in the newest version. Try the menus, **Done**, **Copy Text** and **Show older versions**, in light and dark. Lock the note, open its history and press ⌃⌘L: the sheet closes and "This note is locked" shows.
- **Mac, renaming:** rename a note that others link to, and use **Update Links**, **Not Now** and **Undo** with the mouse. With Vietnamese Telex, leave the title in the middle of a word by clicking in the text, with ⌘N, by choosing another note and, with **Always update**, with ⌘Q: the title is saved whole and the links say the same. Press ⌘-Tab away and back with the cursor in the title: nothing is asked. With a linking note open in a second window, update, then press ⌘Z there. Click the lowest line in the window right after a rename: it stays in view when the bar comes. Listen to the bar with VoiceOver.
- **Windows and Linux, renaming:** the same in the real app window, with Alt+Tab, Ctrl+N and Ctrl+Z, and with Narrator, NVDA or Orca. With **Always update**, close the window with the cursor in the title of a note that many others link to: it may ask whether your last typing was saved, but nothing is lost.
- **Windows and Linux:** in the real app window, open the list on the **Outline** tab, press **Link**, then open **Version History…**, restore a version and undo it with Ctrl+Z. Repeat the lock check with **Lock Now**.
- **iPhone, with the Vietnamese keyboard:** open a note, tap right after a word and type. The word must not be replaced.

## Templates and Today's Note

A **template** is an ordinary note that new notes can start from. You can make and use templates on the Mac, Windows and Linux. The iPhone app has no templates screens yet: templates are left out of its lists (except Trash), and one you find by typing `template:yes` in **Search all notes** opens there as an ordinary note. A template you restore from Trash on the iPhone is in none of its lists: find it on your computer, in **Templates**.

**Making one.** On the Mac choose **Note › Make Template**, or **Make Template** in a note's right-click menu or the toolbar's More menu. In the Windows and Linux app it's **Make Template** in the panel beside the note. **Stop Using as Template** turns it back into a note. You can also start an empty one: on the Mac open **Templates** in the sidebar and press ⌘N; in the Windows and Linux app press **+** next to **Templates**. A template has a banner above its title with **New Note from This**, and you edit it like any note.

**Using one.**

- **Mac:** the arrow on the New Note button, **File › New Note from Template**, or ⌥⌘1 to ⌥⌘9 for the first nine templates in title order. The note goes into the notebook that's selected, otherwise into Inbox.
- **Windows and Linux:** the ▾ beside **New note**, or "New Note from Template" in the Ctrl+K palette. The note goes to Unfiled.

A note from a Personal template stays in Personal when no notebook is selected. On the Mac, **New Note from This** in the banner keeps it in Personal also when a work notebook is selected. **In the Mac's menus and with ⌥⌘1 to ⌥⌘9, a selected notebook wins:** use a Personal template there while a work notebook is selected and the new note, with the template's text, is a work note that agents can read and export writes.

**What is copied:** the text (with its images and recordings), the tags and the status. **Not copied:** the notebook, the pin, the reminder, the due date and the version history. The new note takes the template's title (today's note takes the date).

**Placeholders** are filled in once, when the note is made. Write them exactly like this; anything else in braces stays as written. They are filled in inside code too.

| Write | You get |
|-------|---------|
| `{{title}}` | the title the new note starts with (changing the title later doesn't change the text) |
| `{{date}}` | today's date, like 2026-12-25 |
| `{{time}}` | the time, 24-hour, like 14:05 |
| `{{cursor}}` | nothing: it marks where you start typing |

`{{date}}` and `{{time}}` also work in the template's title.

**Today's Note.** ⇧⌘D (Ctrl+Shift+D on Windows and Linux), also in the New Note menu, the Mac's File menu and menu bar icon, and the Ctrl+K palette. It opens the note whose title is today's date (`2026-12-25`), in any notebook; if there are several, the one created last. Trashed notes and templates don't count. If there is none, it makes one: on the Mac in the selected notebook, otherwise Inbox (always Inbox from the menu bar icon); on Windows and Linux in Unfiled.

**Daily template.** Choose which template today's note is made from: **Settings › General › Daily note template**. The choice syncs. The default is **Blank**. If the chosen template goes to Trash or stops being a template, the picker says **Blank (template missing)** and today's note is blank. A Personal daily template keeps today's note in Personal unless a notebook is selected, even when the note comes out blank; so does a chosen template that has been deleted for good.

**Where templates don't show.** They have their own list, **Templates**. They are left out of All Notes, Inbox, notebooks, tags, statuses, "Edited by agents" and their counts, search, `[[` suggestions and links, backlinks and mentions, export, Spotlight and the menu bar's recent notes. Trashed ones are in Trash. To search them, search in the **Templates** list on the Mac, or add `template:yes` to a search in All Notes or the Ctrl+K palette.

**Agents** have `list_templates`, and `create_note` takes a `template` (its title; upper or lower case doesn't matter). The title the agent gives fills `{{title}}`, its `body` is added after the template's text, its `tags` are added and its `status` replaces the template's. A new note from a Personal template stays in Personal unless the agent names a notebook. Personal templates are hidden from agents like the rest of Personal, unless you [let agents see Personal](#personal).

### Known limits of templates

- An older Waymark shows templates as ordinary notes: an older app also to agents and in its export, an older `waymark-mcp` while the app is closed. An older app also ignores `template` when an agent asks for one. [Update them all](#before-you-update-from-v010).
- A locked note can't be a template, and a template can't be locked.
- A template shows no reminder and no due date. They come back when you stop using it as a template.
- A tag that only templates have is still in the tag list.
- Two devices that each make today's note while offline make two.
- A mirrored export folder removes the file of a note you make a template, at its next export. On another computer that happens once it has synced.

### Check templates by hand

- **Mac, a template:** make a note titled `Bug:` with `{{title}}`, `{{cursor}}` and a code block with `{{date}}` a template. Chips and banner appear, and go with **Stop Using as Template**. Type inside a chip, undo, and copy it: plain characters. Look in light and dark, narrow and full width, and use Find over a chip.
- **Mac, a new note:** **New Note from This** selects the whole title; typing replaces it, Tab goes to the text at `{{cursor}}`. Try Vietnamese Telex in the title and ⌘Z after it, and ⌘Z in the find bar while the caret was in a title. Right after launch, try ⌥⌘1 to ⌥⌘9.
- **Mac on macOS 15:** in a new note the whole title is selected, and ⌘Z in a title is saved (leave the note and reopen it).
- **Mac, menus:** **Make Template** is off for a locked or trashed note, **Stop Using as Template** for a trashed template (also in the toolbar's More menu). With one note open in two windows, **Make Template** in one shows in both. A failure from the menu bar icon or Settings shows an alert.
- **Mac, accessibility:** VoiceOver reads the banner sensibly and in order; the arrow on the New Note button works with VoiceOver and Full Keyboard Access, and opening it makes no note.
- **Windows and Linux:** Ctrl+Shift+D from the tree, the editor and in Vim mode. The menu beside **New note** opens with the arrow keys without making a note, and works twice in a row. **New Note from This** selects the whole title, and typing replaces it; today's note puts the caret at `{{cursor}}`. Chips stay visible while selecting and under the Vim cursor. Type `{` and `}` on a keyboard that uses AltGr. After a sync, the daily template picker is right, and shows **Blank (template missing)** after you trash that template. Drag a template onto a notebook; trash one and restore it.

## Personal

The sidebar has a **Personal** section with its own notebooks, for everyday notes you want kept away from work. A notebook is Personal with everything inside it, and so are its notes. Make one with **New Notebook** in that section, or, on a computer, drag a notebook or note in or out (the Windows and Linux app also has a **Move to Personal** button on a notebook). Inbox stays a work space. All Notes and search in the app include Personal notes.

- **Agents** don't see Personal: they can't list, search, read, change or delete those notes, or create one there, and tags used only there aren't listed. A note whose notebook is missing is treated as Personal. The sidebar says "Agents can't see Personal". To change that, turn on **Let agents see Personal notes** (**Settings › Agents**). It's off by default and syncs to your other devices, and locked notes stay hidden either way.
- **Export**, one-off or a mirrored folder, always skips Personal, whatever the setting says. A mirrored folder drops a note you've just moved into Personal about 10 seconds after you stop editing, or when you quit.
- A notebook you move from Personal to the top level of the sidebar stays Personal. A trashed Personal note whose notebook is gone is restored into a notebook called "Personal".

Personal notes are **not encrypted** on your disk, and they appear in Spotlight. Lock a note for that.

## Locked notes

**Lock Note** encrypts a note's text, history, images, recordings and transcripts with a lock key that only your lock password or lock recovery key opens. **Remove Lock** stores it plain again.

**Update Waymark on every device before you lock anything.** An older version doesn't know about locked notes and would keep the plain one. Waymark refuses to lock while a device in your sync is out of date ("Update Waymark on <names> before locking notes"), or while it can't read the device list (the sync folder or server is out of reach). A device that isn't on the list (it has never synced) can't be checked.

**Password, hint and recovery key.** The first lock asks for a lock password of at least 8 characters and an optional hint. With sync set up, you can enter your recovery key so it also opens locked notes; "I don't have it", or no sync, gives you a new lock recovery key, shown only once: save it somewhere safe. **Waymark can't open locked notes without the lock password or the recovery key.** Change the password in **Settings › General**; the recovery key stays the same, and the hint is cleared.

**Touch ID and Face ID.** Turn on **Use Touch ID** (Mac) or **Use Face ID** (iPhone) to unlock without typing. The lock password always works. The Windows and Linux app has the password only.

**When notes lock again.** One unlock opens all locked notes on that device. They lock after 5 minutes without using a locked note (playing its recording counts as using it), when you choose **Lock Now** (⌃⌘L on the Mac), and when you quit. A slow sync can delay the 5-minute lock. The Mac also locks when it sleeps, its display sleeps or its screen locks. The iPhone locks when you leave the app. The Windows and Linux app does **not** lock on sleep or screen lock.

**What stays visible.** The title, notebook, tags, status, pin, Trash state, dates, due date and reminder (including its message) are not encrypted, so a locked note can still be listed, moved and reminded about. Search matches its title only, its snippet says "Locked", and its notification says "Locked note". Agents, export and Spotlight skip it. On the Mac and iPhone you can't open its images in Quick Look or Preview, share it or drag its images out. In the Windows and Linux app you can't drag a locked note's images out or use the image menu to save or copy them.

**Sync and other devices.** Locked notes sync encrypted with the lock key, and other devices ask for the same lock password. A device that still has a plain copy of a note locked elsewhere merges it into the locked note once it is unlocked; until then it keeps and syncs that copy encrypted with your sync key, not your lock password. Changes that arrive while a device is locked wait, and are merged when you unlock.

**Two lock passwords.** If two devices set up locking before they had synced, Settings says "Two lock passwords are in use". Unlock both and choose **Merge**: notes under the newer password move to the older one. **The newer password stops working, and so does its lock recovery key.** Keep the older one's.

### Known limits of locked notes

- **Copies made before locking stay as they were.** They stay in the sync files of devices that haven't synced since, and images already uploaded stay encrypted with your sync key, not your lock password. Waymark also can't reach Time Machine or other backups, files you exported or shared earlier, or text you copied elsewhere. A mirrored export folder drops the note about 10 seconds after you stop editing (any note, not just this one), or when you quit. A note locked on another device keeps its Spotlight entry on a Mac until Waymark runs and syncs there. An image or recording that an unlocked note also uses stays plain.
- **Other devices keep the plain note until you unlock there.** A device that already had the note holds its images and recordings **unencrypted** until you unlock on that device (and the locked copies have arrived), or until the 30-day cleanup removes them; the cleanup waits while a locked file hasn't arrived. The note's text is kept, and sent in sync files, encrypted with your sync key only, not your lock password, until that device unlocks.
- **A recording in progress when a note is locked from another device** stays unencrypted in `recordings-in-progress/` in the data folder until you unlock.
- **Typing that arrives after a note was locked from another device** is kept until you unlock, encrypted with your sync key only, not your lock password. If it can't be kept, Waymark says so.
- **Lock or unlock a note on one device at a time.** If two devices do it before they have synced, the title can come out mixed or doubled until you correct it, and a new title or new tags from around that time can be undone.
- **After Lock Note or Remove Lock, let every device sync before you change the note's title or tags.** If you change them on two devices before they have synced, the older change can win.
- **Removing the lock of a note in Personal keeps it in Personal.** If another device that hadn't heard of it yet moves the note elsewhere, that move is undone. Rarely, a move out of Personal is also undone if you made it while locked notes were locked on that device and the note's lock was turned on two devices. Move it again once both have synced.
- **Update Waymark on every device.** One with an older version can still undo a change made around a lock on another device, and can take a note out of Personal that way.
- **Touch ID and Face ID protect the saved copy of the key only inside Waymark.** The Keychain item isn't bound to your fingerprint or face (the check is Waymark's own); beyond that, only the Keychain's per-app access protects it.
- **No recording into a locked note** ("Remove the lock to record, or record in another note and move it in."), and recordings in locked notes are never transcribed. Choosing **Lock Note** while recording stops and saves the recording first.
- Text you copy from a locked note's editor goes to the clipboard as usual, including Universal Clipboard.
- The Windows and Linux app unlocks with the password or recovery key only, and doesn't lock on sleep or screen lock.

### Check by hand

The automated tests don't click through the apps, and Touch ID and Face ID weren't tested by the build (they need a real finger or face).

- **Mac:** drag a note and a notebook into and out of Personal; use **New Notebook** in the Personal section and the **Settings › Agents** switch; go through the set-password and unlock sheets; unlock with Touch ID; check that Quick Look and Share are not offered for a locked note; press **Lock Now**; with a note unlocked, check that sleep, display sleep and screen lock each lock it.
- **iPhone:** make a notebook in Personal; set a lock password; lock, unlock with Face ID and remove a lock; with a locked note open, open the app switcher and check it is covered; leave the app and check the note has locked (and that "Not everything was saved" appears only if something couldn't be saved).
- **Windows and Linux (Tauri app):** drag a notebook into and out of Personal and use **Move to Personal**; in **Settings › Agents**, try the Personal switch; in **Settings › General**, set a lock password and press **Lock Now**; lock, unlock and remove a lock on a note; type something, then close the window (the close button or Alt+F4; Waymark defines no Ctrl+Q): it should ask only if something couldn't be saved. If you run it on a Mac, check Cmd+Q does the same.
- **Two devices:** lock a note on one, sync, and check the other shows it locked and opens it with the same password; set a lock password on two devices before they sync, then **Merge**.

## Settings, shortcuts and layout (Windows and Linux)

**Settings** opens with Ctrl+, or the gear button at the bottom of the left bar. Changes apply at once; there is no Save button. Esc or × closes it.

| Section | What is there |
|---|---|
| General | Accent colour, the password for [locked notes](#locked-notes), the daily note template |
| Editor | Font size, line width, tab size, spaces or tabs, line numbers, spell checking, Vim mode, what happens to links [when you rename a note](#when-you-rename-a-note) |
| Keyboard | Every shortcut and the Vim help |
| Sync | Sync setup and devices |
| Agents | Whether agents see [Personal](#personal) notes, and the text that connects an agent |
| Import | Bring notes over from Inkdrop, an Obsidian vault or Markdown files: see [Import](#import) |
| Export | Export once, or keep a folder mirrored |
| About | The version, and addresses to copy |

**Shortcuts.** Ctrl+/ shows them all. With Vim mode on, some Ctrl keys belong to Vim while you are in the editor: see [Vim mode](docs/vim.md).

**Resizing.** Drag the border beside the sidebar, between the two panes or beside the info panel. Double-click a border to put it back. Without a mouse, move to a border with Tab, then use the arrow keys, or press Enter to put it back.

**Hiding.** Ctrl+B hides or shows the sidebar, Ctrl+Alt+I the info panel. Something that needs a hidden panel, such as a button in the left bar or **Due Date…**, shows it again.

**Narrow windows.** When there isn't room for everything, the info panel is hidden first, then the sidebar. They come back when you widen the window. If you ask for a panel there is no room for, the other one gives way.

**Tab in the editor.** With Vim mode on, this is what Tab does while you are inserting.

- While suggestions are showing, Tab takes one.
- In a table, Tab and Shift+Tab go to the next and previous cell.
- In a list, Tab puts the item, and everything under it, one level in. Shift+Tab moves it out.
- Elsewhere, Tab indents and Shift+Tab takes an indent away.
- To leave the editor with the keyboard, press **Esc, then Tab** within 2 seconds. An Esc that only closes the suggestions doesn't count.

### Known limits of settings and layout

- There is no light theme yet.
- Shortcuts can't be changed.
- There is no spell checking on Linux.
- Settings stay on this computer: they don't sync. The lock password, the daily note template, **When renaming a note** and **Let agents see Personal notes** are kept with your notes, so those four do.
- Ctrl+F searches the Markdown source, not the preview.
- A link in the preview has no right-click menu. To copy its text, select it and press Ctrl+C. Its address is in the source.
- In a list numbered 100 or higher that is indented with tabs or 4 spaces, Shift+Tab can turn the next item into plain text in the preview.
- With Vim, `:e` opens only the note with exactly that title (capitals don't matter).

### Check by hand on Windows and Linux

No automated test opens a real window. Check on Windows 11 and on Linux (X11 and Wayland):

**Window and layout**

- Drag each border fast, out of the window and over its edge, let go there, and come back (WebView2 and WebKitGTK must keep hearing the drag). Do the same at 150% display scale.
- Press Alt+Tab in the middle of a drag.
- Make the window 900×600 with two panes, then wider again.
- In a small window, open **Settings › General**, type `1234` as password and again to verify, then press **Set**: the message at the end can be seen.
- With Narrator or NVDA, and with Orca: each border says its name and value and the arrow keys reach it; Settings is announced; nothing behind it is read.

**Keys and typing**

- On US, German, French and Polish keyboards, `{ } [ ] \ @` typed with AltGr appear in the editor. Ctrl+Alt+I, Ctrl+/, Ctrl+[ and Ctrl+1 work; they may be missed only where AltGr types that sign, or the system reports Ctrl+Alt as AltGr.
- Ctrl+P, Ctrl+F, Ctrl+N, Ctrl+Shift+R and Ctrl+S, in and out of the editor, with Vim on and off: the web view opens no print, find or save window or new window of its own, and doesn't reload. F5 and Ctrl+R don't reload on Windows.
- With Settings open, press Ctrl+Z: the note behind stays as it was.
- In the title, press Ctrl+Z more often than there is to undo: the text stays as it was.
- Type half a new notebook name, then press Ctrl+B (on Linux above all): the name is not lost.
- With Vim: `"+y` and `"+p` work with another app; Esc then Tab leaves the editor and Shift+Tab comes back; Ctrl+X cuts while inserting; see how far Ctrl+F, Ctrl+D, Ctrl+E and Ctrl+Y scroll.
- With an input method (Vietnamese Telex, Japanese), press Tab in a list and in a table. On Linux with ibus, a Tab that ends a Vietnamese word may need a second press; also try Esc then Tab.
- Spell checking works on Windows.

**Closing, menus and dropped files**

- While a recovery key is on the screen, close the window, also from the taskbar with the window minimised: Waymark asks first.
- Set up an account on a sync server and end Waymark in the task manager while its recovery key is on the screen: at the next start Settings opens with the key, its server and its user.
- On Linux, right-click selected text, a picture and empty space: a menu comes for the first two only.
- Drop a file from the file manager on the window, on Settings, on the preview and on the editor: Waymark is never replaced by the file, and a picture dropped on the editor is added to the note.

**settings.json**

- Edit it in Notepad while Waymark is closed; then break it; then make it read-only. On Windows also try it held open by another program.
- Change the font size several times quickly, then compare the file with the window.
- Start Waymark a second time while it is open: the open window comes forward.
- Update from v0.1.0 with Vim on: it is still on.

## Use it from Claude Code (or any MCP client)

Download `waymark-mcp` for your OS from the same release and put it on your `PATH`. Then:

```sh
claude mcp add waymark -- waymark-mcp
```

While the Waymark app is running, agent edits go through it and appear live. When it's closed, `waymark-mcp` opens your notes directly. Use `--data-dir <folder>` (or `WAYMARK_DATA_DIR`) to point it at a different vault.

## Run on your own iPhone

There is no App Store build: you build the app with Xcode and sign it with your own Apple ID (a free one works). You need a Mac with Xcode, an iPhone on iOS 18 or newer, Rust, and `xcodegen`:

```sh
brew install xcodegen
rustup target add aarch64-apple-ios aarch64-apple-ios-sim
```

1. On the iPhone, turn on **Settings › Privacy & Security › Developer Mode** (the phone restarts). If the switch isn't there yet, connect the phone to your Mac with Xcode open.
2. Build the Rust core, generate the project and open it:

   ```sh
   apple/scripts/build-core.sh --ios
   xcodegen --spec apple/project.yml
   open apple/Waymark.xcodeproj
   ```

   Run `build-core.sh --ios` again after a fresh clone, and after building the Mac app (a Mac build removes the iPhone libraries). Xcode compiles the Swift package before the app's own build step, so skipping this fails the build.
3. Set up signing. Make your signing file (git ignores it):

   ```sh
   cp apple/WaymarkPhone/Local.xcconfig.example apple/WaymarkPhone/Local.xcconfig
   ```

   Add your Apple ID in **Xcode › Settings › Accounts**. To find your personal team id, pick your team in the WaymarkPhone target's **Signing & Capabilities** tab, then run:

   ```sh
   grep DEVELOPMENT_TEAM apple/Waymark.xcodeproj/project.pbxproj
   ```

   In `Local.xcconfig`, set `DEVELOPMENT_TEAM` to that id and `PRODUCT_BUNDLE_IDENTIFIER` to an id of your own (for example `com.yourname.waymark`). Then run `xcodegen --spec apple/project.yml` again: it replaces what you picked in Xcode, so the file is what counts from now on.
4. Choose the **WaymarkPhone** scheme and your iPhone, then press **Run**.
5. The first time, iOS refuses to open the app. On the phone, go to **Settings › General › VPN & Device Management**, tap your developer profile and trust it.

With a free Apple ID the app stops opening after **7 days**: press Run again to renew it. Your notes stay on the phone across rebuilds as long as the bundle id and team stay the same. Deleting the app deletes them.

The iPhone app syncs only through a [Waymark sync server](crates/server/README.md), not a sync folder. To get your notes, choose **Join a synced vault** on first launch, or later **Settings › Sync**. Agents can't connect to the phone itself; their edits arrive through sync.

### Check by hand on your phone

The automated tests can't type with a composing keyboard or judge colours. After installing, check:

- With the Vietnamese Telex keyboard (or another composing keyboard), type a few words, leave the note and reopen it: nothing is lost or doubled.
- Type `[[` and part of a title, and tap a suggestion while the last word is still being composed: you get the whole `[[Title]]`.
- After an agent edits a note and it syncs to the phone, the changed lines are tinted and readable in light and dark mode.

## Where your data lives

| What | Where |
|------|-------|
| Notes, search index, images | macOS `~/Library/Application Support/app.waymark.desktop/vault`, Windows `%APPDATA%\app.waymark.desktop\vault`, Linux `~/.local/share/app.waymark.desktop/vault` |
| Sync passphrase-derived key | your OS keychain (only once sync is set up) |
| Sync folder | wherever you chose; it holds only encrypted files |
| Settings (Windows and Linux) | `settings.json`, in the `vault` folder above |

**`settings.json`** holds this computer's editor, colour and layout settings. You can edit it while Waymark is closed; an edit made while it is open is used from the next start. A value that isn't allowed, such as a font size of 24, becomes its default, and the rest stays. If the file isn't valid JSON, Waymark uses the default settings, keeps your file as `settings.json.broken` (replacing an earlier one) and tells you. If the file is read-only, Waymark says it couldn't save, and your changes last until you close it.

If a note's file gets damaged (by a full disk or another program), your other notes still sync. Waymark brings the note back from your sync folder or server if a whole copy is there, and keeps the damaged file beside it, ending in `.damaged`. Typing that had never synced comes back as a separate note: for "Plans" it's called "Plans (recovered)". Not so in a locked note: what you typed there and hadn't synced can't be brought back. Until the note is back, the sync status names it.

**Empty Trash** deletes notes for good on all your devices. If a device can't remove a note's file (another program holds it, or its permissions forbid it), the note stays in the Trash there and can't be edited or restored. Waymark names it when you sync or empty the Trash, and tries again each time and at every start. It does the same if it can't remove the readable copy of a note that is locked now.

## Develop

You need Rust (stable), Node 22+, pnpm 9, and on Linux the [Tauri system libraries](https://v2.tauri.app/start/prerequisites/).

```sh
cd app && pnpm install && pnpm tauri dev   # run the app
cargo test --workspace                      # Rust tests
cd app && pnpm test                         # UI tests
```

What comes next is in the [Roadmap](https://github.com/thanhphuchuynh/waymark/issues/20); every design and plan is listed in [docs/README.md](docs/README.md).

To build along, start with [CONTRIBUTING.md](CONTRIBUTING.md) and [docs/architecture.md](docs/architecture.md).

### Building the Mac app's core

The native Mac app (in progress, `apple/`) reaches the Rust core through UniFFI.
`apple/scripts/build-core.sh` builds `crates/ffi` into `apple/build/WaymarkCore.xcframework`
and generates the Swift bindings; then `swift test --package-path apple/WaymarkKit` runs the
Swift tests. Add `--universal` for an Intel + Apple Silicon build (needs
`rustup target add x86_64-apple-darwin`).

To build and run the Mac app itself (needs Xcode and `brew install xcodegen`):

```sh
xcodegen --spec apple/project.yml
xcodebuild -project apple/Waymark.xcodeproj -scheme Waymark -derivedDataPath apple/build/dd build
open apple/build/dd/Build/Products/Debug/Waymark.app --args --data-dir /tmp/waymark-try
```

Leave out `--args --data-dir …` to open the same notes as the Tauri app (only one of the two can have them open at a time).

## License

Licensed under either of [MIT](LICENSE-MIT) or [Apache-2.0](LICENSE-APACHE), at your option.
