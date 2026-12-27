# Personal space, locked notes, audio recordings and text in images: design

Status: approved 2026-12-22
Shared rules: `2026-12-22-shared-rules.md` applies and wins where this document differs.
Mockups: Waymark mockup artifact, row "Personal space, locked notes, audio and images" (boards MacLocked, MacAudio, MacImages).

## Why

Waymark is a developer notes app, but the user also wants to use it for everyday notes, the way Apple Notes is used: private notes kept away from work and agents, notes behind Touch ID, voice recordings with a transcript (practising English listening tests is the first use), and photos of pages whose text can be searched and copied.

Four features, designed together because they share one idea: text that Waymark makes for you (a transcript, the words in a photo) behaves like note text, and anything private stays out of search, agents and export.

## Goals

1. **Personal space.** A Personal section in the sidebar with its own notebooks. Agents never see Personal notes.
2. **Locked notes.** Any note can be locked. A locked note's text, recordings, transcripts and images are encrypted on disk and need Touch ID or the lock password to open.
3. **Audio recordings with transcripts.** Record into a note; the transcript appears while recording, on the device, offline. Play back with the spoken word highlighted. Transcripts are searchable.
4. **Text in images.** Words in images are recognised on the device when the image is added. Search finds them, and you can select, copy and look up text in the image, or open it in a viewer with its text beside it.

## Non-goals

- Editing a transcript in place (v1: Insert into Note copies it as normal text you can edit).
- Recording and transcribing in the Tauri app (Windows/Linux). It plays recordings and shows synced transcripts and image text.
- Document scanning, drawing and markup on images.
- Transcribing phone calls or system audio. Microphone only, plus audio files you drop in.
- Hiding locked notes' titles (titles stay visible, as in Apple Notes).
- Protecting against malware running as the user while notes are unlocked.

## Anti-goals

- Anything sent to a server for transcription or text recognition.
- A locked note's text ever written to disk, the index, Spotlight, export or an agent unencrypted.
- A forgotten lock password silently losing notes.

## Approaches

**Locked notes: what "locked" means.**
- (a) A Touch ID screen in front of a normal note. Cheap, but the text stays readable on disk, in search and by agents. Rejected: it doesn't match what Apple Notes promises.
- (b) **Chosen:** the note is encrypted with a lock key; Touch ID or the lock password releases the key. Costs real work in storage, sync and search, but it's what the user expects.

**Lock password.** The user picked a separate lock password over reusing the sync account password, because it also works for people who never sync.

**Where recognised text lives.**
- (a) Recognised again on every device. Wasteful, and Windows/Linux can't do it.
- (b) A separate sidecar blob per image or recording. Another kind of file to sync, store and garbage-collect.
- (c) **Chosen:** inside the note itself (the note's Loro document gets a `media` map). It syncs, merges and goes into version history with no new file kind, and when the note is locked it's encrypted with everything else.

**Transcription engine.** Apple's on-device speech recognition on the Mac and iPhone (chosen). Whisper-class models are an option later for Windows/Linux, out of scope here.

## Design

### 1. Personal space

- **Model.** `Notebook` gains `personal: bool` (top-level notebooks only; children inherit). A note is Personal when its notebook is. Inbox stays a work space.
- **Sidebar.** A Personal section between Library and Notebooks, with its own notebooks and a quiet line "Agents can't see Personal". New Notebook in that section makes a Personal notebook. Dragging a note or notebook in or out of Personal moves it.
- **Agents.** Every agent tool (`waymark-mcp` and the app's agent endpoint, both through `crates/core/src/tools.rs`) treats Personal notes as not existing: list and search skip them, read/edit/delete answer "not found", create cannot target a Personal notebook. Enforced in the core, not in each app.
- **Export folder.** Personal notes are skipped by the one-way Markdown export.
- **Spotlight.** Unlocked Personal notes stay in Spotlight; it's the user's own Mac. Locked notes never are (below).
- **Setting.** Settings › Agents › "Let agents see Personal notes", off by default. Stored in the workspace document (synced, my call) so the core, `waymark-mcp` and every Mac read the same value. Locked notes stay hidden even when it's on.

### 2. Locked notes

**Keys.**
- A random 32-byte **lock key** encrypts locked notes. Each key has a short random `key_id`.
- The workspace document holds a `lock_keys` map: `key_id` → the key wrapped by the **lock password** (Argon2id with the vault's KDF defaults, same code as `crypto.rs`), the key wrapped by a **lock recovery key**, and an optional password hint. Each locked note records which `key_id` sealed it.
- **Recovery key, my call.** The vault's existing recovery key is never stored (only shown once), so it can't be reused silently. The first-lock sheet asks: "Enter your recovery key so it can also open locked notes", with "I don't have it" making a new lock recovery key shown once. Local-only vaults always get a new one. Never the master key: that sits in the Keychain without Touch ID and would make the lock no stronger than sync.
- **One key per vault in practice.** If a lock key already exists (seen through sync), setting up locking on another device asks for that key's password instead of making a new one. If two devices made keys before they synced, both stay in the map; unlocking tries the password against each; Settings shows "Two lock passwords are in use" with a Merge action that re-seals the second key's notes under the first once both are unlocked. A local vault with locked notes merged into a server account keeps its key the same way. No note is ever left with a key that isn't in the map.
- Changing the password rewraps that one key in place (concurrent changes: one password wins; the key and the recovery key still open everything). Notes aren't re-encrypted.

**Touch ID.**
- With "Use Touch ID" on, the lock key is also kept in the login Keychain for this Mac. Opening a locked note runs `LAContext` with `.deviceOwnerAuthenticationWithBiometrics`; on success the app reads the key. "Use Lock Password…" falls back to the password.
- Known limit, my call: the unsigned app can't use a Keychain item bound to biometrics (that needs the data-protection keychain and a signed app). The key is protected by the login Keychain's per-app access, and Touch ID is a gate in the app. When the app is signed, move the key to a `.biometryCurrentSet` item.
- iPhone: Face ID the same way, after the iOS app exists.

**Unlocked session.** Unlocking opens all locked notes on that device. They lock again together after 5 minutes without using a locked note, when the Mac sleeps or the screen locks, when the app quits, or with Lock Now (⌃⌘L, also a toolbar button). The key is held only in memory and zeroed when locking. Playing a locked recording counts as using it.

**What stays plain: the locked-note record.**
- While a note is locked, its metadata lives in the workspace document under `locked_notes[id]`: title, notebook, tags, status, pinned, trashed, created/updated times, the reminder entries (`reminder`, `reminder_done`, `reminder_snooze`, from the reminders design), `key_id`, and its list of media blob ids (below). This is the source of truth for those fields while locked: renames, moves, Trash and pinning on a locked note edit this record, on any device, without the key. It merges like the rest of the workspace document.
- So a device that never unlocked can show the title, list it in its notebook, know it's Personal, use it as a link target, and rebuild its index (the rebuild reads `locked_notes` instead of a `.loro` file).

**What's sealed.**
- The note's whole Loro document (body, history, `media` map) is sealed with the lock key into `notes/<id>.locked` (XChaCha20-Poly1305 via the existing `seal/open`). The plain `.loro` file is deleted.
- The index keeps the title only: no body in FTS, snippet "Locked", no backlinks out of it, no `[[` suggestions from its text. Links to it still show its title.
- Spotlight item removed; export skipped; agents treat it as not existing (even with the Personal setting on); Shortcuts actions and future widgets never return its text.
- Locking a note while it's open replaces the editor with "This note is locked" right away.

**Locking.** The locking device seals the note, writes `locked_notes[id]`, deletes its plain file, and forces a fresh sync snapshot at its next round (below). Other devices, on seeing `locked_notes[id]`, first send any plain edits they still hold for it, then delete their plain copy and from then on only keep the sealed one. **Remove Lock** (password or Touch ID) writes the record's fields back into the note document, removes the record, and stores it plain again.

**Sync.**
- Change-file entries for a locked note use the key `lnote:<id>` and carry `seal(lock_key, update)`. A device that is locked and receives them, or receives late plain `note:<id>` updates for a note it knows is locked, keeps them in `pending/<id>/`, sealed (plain stragglers are sealed with the vault master key, the only key it has), and merges them the next time it unlocks. Nothing locked is written to disk plain.
- **Snapshots.** A snapshot includes, for every locked note, the newest sealed document the device has plus every sealed pending entry, as opaque bytes. It never claims to cover changes it didn't include, so `prune` can't delete anything a new device would need. When it next unlocks, the device folds pending entries into the sealed document.
- **Old plain copies.** Locking forces each device to write a fresh snapshot without the plain note at its next round and to prune its older snapshots and change files as usual. Known limit, stated in the lock sheet's help: copies made before locking remain in sync files of devices that haven't run since (until they run or are removed from Devices), and in images already uploaded (below). Those are still encrypted with the vault key; they're just not behind the lock password.

**Media of locked notes.**
- New images and recordings added to a locked note are stored on disk sealed with the lock key (`media/<id>.locked`) and uploaded as blobs named by `HMAC(lock_key, content hash)`, so they never share a name with a plain copy and the name gives nothing away. The server's path shape (`blobs/<64 hex>.bin`) and write-once rule don't change. A locked device checks these blobs by their vault seal only; an unlocked one also checks the content hash.
- Images and recordings the note already had when it was locked are re-stored sealed on this Mac; a plain copy is deleted when no unlocked note uses it. Their plain blobs already in sync stay (known limit above).
- Cleanup (`collect_images`) adds the media blob ids listed in `locked_notes` to the "in use" set, so a locked note's files aren't deleted after 30 days.
- **Recording into a locked note isn't offered in v1** (my call): the recorder and the speech engine write to a plain file while recording. Record is disabled there with "Remove the lock to record, or record in another note and move it in." Dropping an audio file into a locked note works: it's sealed on import.

**Older Waymark versions.** Old clients don't know `locked_notes` and would keep the plain note. Each device's sync state file gains its Waymark version; the first-lock sheet lists synced devices that report an older version or none ("Update Waymark on Mac mini before locking notes") and locking waits until they're updated or removed. Known limit: a device that hasn't synced since cannot be detected until it does.

**First lock.** The "Set lock password" sheet from the mockup: password, verify, hint, Use Touch ID, the recovery-key step above, and the warning that Waymark can't open locked notes without the password or recovery key.

### 3. Audio recordings with transcripts

**In the note.** A recording is one Markdown line: `![Questions 98–100](wm-audio://<hash>)`. The editor shows it as a card (title, date, length, Play, the first transcript line, a progress bar while playing). The Markdown file stays plain text.

**Files.**
- The media store (today's `images.rs`) accepts audio: M4A/AAC, MP3, WAV, sniffed by magic bytes. Images keep their 20 MB limit; audio files up to 200 MB (about 7 hours at the recording format below). The sync server's 512 MB file limit covers it.
- Recordings are AAC in M4A, mono, 64 kbps, about 29 MB an hour.
- Garbage collection already removes unused files after 30 days; it applies to audio too.

**Transcripts.** Stored in the note's `media` map, keyed by file hash: language, full text, and word timings (start, end, per word) for highlighting. About 200 KB for an hour of speech. Transcripts sync and merge with the note and are encrypted when it's locked.

**Recording (Mac).**
- Record (⌥⌘R, toolbar button, Note menu) inserts a card at the cursor and opens the right panel: "Recording… · Transcribing on this Mac · <language>", live transcript, level meter, timer, Stop.
- Speech: `SpeechAnalyzer`/`SpeechTranscriber` on macOS 26 and later; on macOS 15, `SFSpeechRecognizer` with `requiresOnDeviceRecognition`. If the language model isn't downloaded, the panel offers to download it from Apple (the system does it) or record without a transcript and transcribe later.
- Language: Settings › Recording › Transcription language (defaults to the system language), and a menu in the panel.
- Permissions: microphone and speech recognition prompts on first use. Known limit of the unsigned build: macOS may ask again after updates.
- Recording continues when you switch notes (not available in locked notes, see section 2); the panel stays on the recording. Quitting asks first.
- Dropping or importing an audio file adds a card and transcribes it in the background.

**Playing.** The right panel (mockup "Playing"): transcript with past lines grey and the current word highlighted, ↺15 / play-pause / 15↻, speed (0.75×, 1×, 1.25×, 1.5×, 2×), Copy Transcript, Insert into Note. Clicking a word seeks there. Space plays/pauses when the panel has focus.

**Search and agents.** Transcript text goes into a new FTS column (`media`); a hit shows "Found in recording". Agents' `read_note` appends transcripts after the body under `## Transcript: <title>`; `search_notes` searches them. Personal and locked rules apply.

**Tauri app.** Shows the card, plays the file in its preview with the transcript highlighted (word timings are in the note), and searches transcripts. No recording.

### 4. Text in images

**Recognising.** When an image is added (paste, drop, import, sync from a device that hasn't recognised it), the Mac runs Vision's text recognition (accurate level, automatic language) in the background and stores the result in the note's `media` map: lines of text with their positions. If another device already stored it, nothing is recomputed.

**Selecting.** In the editor, images get VisionKit's Live Text overlay (`ImageAnalysisOverlayView`): drag to select text, right-click for Copy, Look Up, Translate, plus Waymark's Search Waymark, Copy All Text in Image, and Open Image. Space opens Quick Look.

**Viewer.** Clicking an image opens the right panel (mockup "Viewer"): zoomable image, "Text in this image" line by line (hovering a line highlights it in the image), Copy Text, Insert into Note, Open in Preview. Same panel position as the recording panel; only one is open at a time.

**Search and agents.** Image text goes into the same `media` FTS column; a hit shows "Found in image", and the matched words are highlighted on the image. Agents' `read_note` appends `## Text in image: <alt text or file name>`. Personal and locked rules apply.

**Tauri app.** Searches image text and shows it in the image viewer; no recognising.

## Build order (for the plans later)

1. Core: `media` map in notes, audio in the media store, `media` FTS column, agent tools include transcripts and image text.
2. Mac: text in images (Vision + VisionKit + viewer). Smallest, proves the `media` map.
3. Mac: audio recording, transcription and playback panel.
4. Core + Mac: Personal space.
5. Core + Mac: locked notes (keys, sealed storage, sync inner seal, pending queue, Touch ID).
6. Tauri: playback, transcripts, image text, Personal and locked UI (password only).

## Constraints

- On-device only for speech and text recognition; no network calls from Waymark for either.
- Mac app minimum stays macOS 15; newer speech APIs used when available.
- Unsigned (ad-hoc) Mac app: no entitlements that need a developer account.
- Existing crypto (`crypto.rs`: Argon2id defaults, `seal/open`) is reused; no new crypto primitives.
- Tests never touch the user's real vault or Keychain (temp `--data-dir`, `keychain: false`).

## Left to the builder

- Exact FTS ranking between body, transcript and image text hits.
- The card and panel's exact layout within the mockups.
- How word timings are compressed in the `media` map.
- How long the recognition queue waits before running on a busy Mac.

## Calls made while building

§1 and §2 (Personal and locked notes), 2026-12-24.

Personal:

- All Notes and in-app search include Personal notes. Inbox stays work. The Personal section lists its notebooks and has no "all Personal" row.
- `Notebook.personal` is filled in on every node as the inherited value; only top-level nodes store it. Moving a notebook under a parent clears its own flag, but a notebook moved to the top level keeps the Personal flag it inherited. `set_notebook_personal` moves the notebook to the top level of that section. Same-name merging pairs only notebooks in the same section.
- Agents and export treat a note whose notebook is unknown or deleted as Personal.
- A note trashed while Personal remembers it. Restored after its notebook is gone, it goes into a top-level Personal notebook called "Personal".
- While Personal is hidden, `list_notebooks` leaves out Personal notebooks, `list_tags` leaves out tags used only on Personal or locked notes, and an agent's `notebook` path never resolves to a Personal notebook (a work one of that name is made).
- The export (mirror and one-off) skips Personal and locked notes.

Locked notes:

- A lock password has at least 8 characters.
- The vault recovery key offered at first lock is checked against the sync target's `vault.json`. With no sync target, only a new lock recovery key is offered.
- `locked_notes[id]` is a nested Loro map: the note `meta` field names, a `reminder_done` map, `key_id` and a `media` map (blob id → true), merged per field. `NoteMeta.locked` is true when the record is present; the note document stores no flag.
- Late plain edits merged into a locked note bring their body and `media` changes. When a note's metadata changes on both sides of a lock that comes or goes, each field keeps the last change that no other change of it knew of, and a move into Personal wins over one that didn't know of it. A lock that comes or goes is no change, and nor is a device's copy of another's change. One exception (ruled 2026-12-26): Remove Lock on a note in Personal counts as a move into Personal towards moves that didn't know of it, as the note would else end up plain in a notebook that agents read. Lock Note stays no change. `last_word.rs` reads this from the history of both documents; a commit of copies carries the message `copied:<the changes it saw in the other document>`. A late title or tags stay in the sealed text until Remove Lock.
- Where that falls short: titles and tags are still compared by value. One changed and changed back on one side, before the other side's change arrives, counts as unchanged there; and a device that takes such a late title over, not knowing yet that someone has undone it elsewhere, can bring it back. A device that locked a note with changes not sent yet, and whose lock went out without the text, holds the others up: until it unlocks and syncs, no device can tell what that lock knew of, and each goes by value and can show an older notebook, pin or due date than it should. What stays in the end is right. As agents read a plain note, one thing is safe meanwhile: a move into Personal that nobody is known to have undone holds, also if only the copy such a lock made tells of it. A device that puts the note there for that says so (`copied:?<the changes it saw>`), so whoever moves it out again knew of it.
- If only a damaged file had the version that a lock or a Remove Lock names, no device ever gets it. The repair of the note names another one for that lock, once the note is saved; the lost one says nothing from then on. What was changed before the lost lock and never went out is only in what it copied. So where that differs from the note as it was put right, it counts as a change, at its record's time. Falls short: if another device changed the same field, and that was in the store before the repair, nobody can tell whether the lock knew of it, and a change made shortly before the lock can be undone.
- Remove Lock resets the note's exported version so it is sent whole again as `note:<id>`.
- Plain stragglers in `pending/` are sealed with the vault key, entries of a locked note with its lock key. Both are merged at unlock: the app gives the vault its sync key when it opens. If the keychain refuses that key, the plain ones wait for the first sync round.
- A snapshot carries each locked note's sealed file and sealed pending entries as `lnote:<id>`, and plain stragglers as `note:<id>`.
- A sealed entry is never dropped because there is no record or no key for it. It waits in `pending/`, and is merged into a plain note only when a removed-lock tombstone (written by Remove Lock) exists.
- A late edit to a note that became locked with no key held here is kept as a plain pending entry (vault key) until unlock, and the user is told whether typing was kept. Vim registers are cleared when a note locks.
- `lock_now` always forgets the keys, then reports any save failure; what couldn't be saved is held sealed.
- Each device's sync state gains `version`; one without it is outdated. The runtime refuses to lock while any synced device is outdated, and also when it can't read the device list (no key, missing folder, unreachable server), so locking needs the sync target in reach. The core doesn't check.
- A plain note that references a blob only a locked note has gets a plain copy, only with the key held.
- Merging two keys needs both unlocked and keeps the older. The other key is kept sealed under it (`retired_lock_keys`), and any device holding the kept key re-seals whatever still uses the retired one. The retired recovery key stops working.
- Unlocking with a password tries it on every key. Changing it takes the old password, keeps the key and any Touch ID copy, and clears the hint.
- Touch ID / Face ID keys are Keychain generic passwords (service `app.waymark.lock`, account `<key_id>`). Tests and `--data-dir` runs use an in-memory keychain.
- `Error::NoteLocked` maps to `WaymarkError::NoteLocked`; a wrong password is `Invalid("Wrong lock password")`. The index snippet is "Locked".
- Images in a locked note are recognised only while unlocked, in memory. Its recordings are never transcribed. No Quick Look, Open in Preview, Share or drag-out.
- Lock Note during a recording stops and saves it first. A recording whose note was locked from elsewhere stays plain in `recordings-in-progress/` until unlock, then is sealed into the note.
- A note's text, images, audio and inspector content are dropped as soon as it is locked with no held key that opens it, and the placeholder follows the same rule. Typed text is sealed into the note first; if that fails it is kept and reported.
- The 5-minute idle lock runs in the runtime's loop. The apps add quit and Lock Now; the Mac adds sleep and screen lock, and the iPhone locks in the background and covers its window as soon as it isn't active. The Tauri app doesn't lock on sleep or screen lock.
- Mac lock settings are in Settings › General › Locked Notes; Tauri has a Privacy panel.
- Purging a locked note deletes its record, sealed file and pending entries; its sealed media go through the 30-day cleanup. The plain images of a just-locked note are deleted on the locking device when no unlocked note uses them; blobs already uploaded stay.

§3 and §4 (audio and text in images), 2026-12-24.

- Media text that arrives without a note edit is tracked in an `unsent` table in the index, so sync sends it (sync otherwise only sends notes whose `updated_at` moved).
- An agent that writes a whole note body back with the transcript and image-text sections `read_note` appended has an exact trailing copy of them stripped. Edits made inside those sections are still pasted into the body.
- Images are recognised from one hook where the app adds an image, shared by the Mac and iPhone.
- Quick Look and Open in Preview write a plain copy of the image to a private temporary folder, cleared at quit and launch. The locked-notes plan must forbid this for locked notes.
- Image spacing in the Mac editor is recomputed when the column width changes, so the new side panel doesn't overlap images.
- While recording, a PCM copy (`.caf`, about 350 MB an hour) is kept beside the M4A, because an M4A cut off mid-write can't be read. It's deleted at Stop.
- Recordings can't be played while recording, on either platform: playing breaks the recording's input.
- The iPhone has no ⌥⌘R or Space shortcut for a hardware keyboard.
- The viewer's state, the card-position tracker and the current-word logic live in WaymarkKit, shared by both apps.
- The Tauri app gets only the "Found in …" search label for now; playback and transcripts there wait for its own plan.

Not built from §3 and §4: adding an audio file by drop or import into a note (Apple Notes import does bring recordings), and highlighting search matches on an image.
